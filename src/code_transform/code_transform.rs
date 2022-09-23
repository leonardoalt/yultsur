use code_transform::evm_opcodes;
use code_transform::AssemblyItem;
use code_transform::U256;
use dialect::{Dialect, EVMDialect};
use std::collections::HashMap;
use visitor::ASTVisitor;
use yul::*;

pub struct CodeTransform {
    label_counter: u16,
    stack_height: u64,
    variable_stack_pos: HashMap<u64, u64>,
    function_info: HashMap<u64, FunctionInfo>,
    loop_info: Vec<ForLoopInfo>,
    items: Vec<AssemblyItem>,
}

#[derive(Clone)]
struct FunctionInfo {
    label_id: u16,
    parameters: u64,
    returns: u64,
}

struct ForLoopInfo {
    post: u16,
    done: u16,
    stack_height: u64,
}

fn dup_n(n: u64) -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::dup_n(n))
}

fn swap_n(n: u64) -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::swap_n(n))
}

fn jump() -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::jump())
}

fn jumpi() -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::jumpi())
}

fn pop() -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::pop())
}

fn iszero() -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::builtin_to_opcode("iszero"))
}

fn stack_difference_of_opcode(opcode: u8) -> i64 {
    if evm_opcodes::dup_n(1) <= opcode && opcode <= evm_opcodes::dup_n(16) {
        1
    } else if evm_opcodes::swap_n(1) <= opcode && opcode <= evm_opcodes::swap_n(16) {
        0
    } else if evm_opcodes::push_n(1) <= opcode && opcode <= evm_opcodes::push_n(16) {
        1
    } else if opcode == evm_opcodes::jumpdest() {
        0
    } else {
        let builtin = EVMDialect::builtin(evm_opcodes::opcode_to_builtin(opcode)).unwrap();
        builtin.parameters as i64 - builtin.returns as i64
    }
}

fn stack_difference(item: &AssemblyItem) -> i64 {
    match item {
        AssemblyItem::Opcode(opcode) => stack_difference_of_opcode(*opcode),
        AssemblyItem::PushConstant(_) => 1,
        AssemblyItem::Label(_) => 0,
        AssemblyItem::LabelReference(_) => 1,
    }
}

impl CodeTransform {
    pub fn new() -> Self {
        Self {
            label_counter: 0,
            stack_height: 0,
            variable_stack_pos: HashMap::new(),
            function_info: HashMap::new(),
            loop_info: Vec::new(),
            items: vec![],
        }
    }
    pub fn take_items(&mut self) -> Vec<AssemblyItem> {
        std::mem::take(&mut self.items)
    }

    fn append(&mut self, item: AssemblyItem) {
        self.stack_height = (self.stack_height as i64 + stack_difference(&item)) as u64;
        self.items.push(item);
    }
    fn variable_stack_depth(&self, id: u64) -> u64 {
        self.variable_stack_pos[&id] + self.stack_height
    }
    fn new_label_id(&mut self) -> u16 {
        self.label_counter += 1;
        self.label_counter
    }
    fn push_new_label(&mut self) -> AssemblyItem {
        let label = self.new_label_id();
        self.append(AssemblyItem::LabelReference(label));
        AssemblyItem::Label(label)
    }
    fn jump_to(&mut self, label: u16) {
        self.append(AssemblyItem::LabelReference(label));
        self.append(jump());
    }
    fn pop_until_stack_height(&mut self, height: u64) {
        while height > self.stack_height {
            self.append(pop())
        }
    }
}

impl ASTVisitor for CodeTransform {
    fn visit_block(&mut self, block: &Block) {
        let mut vars_to_pop = 0;
        for s in &block.statements {
            match s {
                Statement::FunctionDefinition(f) => {
                    if let IdentifierID::Declaration(id) = f.name.id {
                        let label_id = self.new_label_id();
                        self.function_info.insert(
                            id,
                            FunctionInfo {
                                label_id,
                                parameters: f.parameters.len() as u64,
                                returns: f.returns.len() as u64,
                            },
                        );
                    } else {
                        panic!()
                    }
                }
                Statement::VariableDeclaration(var_decl) => {
                    vars_to_pop += var_decl.variables.len();
                }
                _ => {}
            }
        }

        block
            .statements
            .iter()
            .for_each(|st| self.visit_statement(st));

        for _i in 0..vars_to_pop {
            self.append(pop())
        }
    }

    fn visit_function_definition(&mut self, fun_def: &FunctionDefinition) {
        let after = self.push_new_label();
        self.append(jump());

        let outer_stack_height = self.stack_height;
        let function_info = if let IdentifierID::Declaration(id) = fun_def.name.id {
            self.function_info[&id].clone()
        } else {
            panic!()
        };

        self.append(AssemblyItem::Label(function_info.label_id));

        // TODO reuse code in exit_variable_declaration
        for (i, var) in fun_def.parameters.iter().enumerate() {
            if let IdentifierID::Declaration(id) = var.id {
                self.variable_stack_pos
                    .insert(id, function_info.parameters - i as u64);
            } else {
                panic!()
            }
        }
        self.stack_height = function_info.parameters + 1;
        // TODO reuse code in exit_variable_declaration
        for (i, var) in fun_def.returns.iter().enumerate() {
            if let IdentifierID::Declaration(id) = var.id {
                self.variable_stack_pos
                    .insert(id, 1 + function_info.parameters + i as u64);
            } else {
                panic!()
            }
            self.append(AssemblyItem::PushConstant(U256::zero()));
        }

        self.visit_block(&fun_def.body);

        let mut desired_layout = Vec::new();
        // return label goes to top of stack
        desired_layout.push(Some(function_info.returns));
        desired_layout.append(&mut vec![None; function_info.parameters as usize]);
        desired_layout.append(&mut (0..function_info.parameters).map(|i| Some(i)).collect());

        loop {
            if desired_layout.is_empty() {
                break;
            }
            let maybe_d = desired_layout.last().unwrap().clone();
            match maybe_d {
                Some(d) => {
                    self.append(swap_n(self.stack_height - d - 1));
                    let top = desired_layout.len() - 1;
                    desired_layout.swap(d as usize, top);
                }
                None => {
                    self.append(pop());
                    desired_layout.pop();
                }
            }
        }
        self.append(jump());
        assert_eq!(self.stack_height, 0);

        self.stack_height = outer_stack_height;
        self.append(after)
    }

    fn exit_variable_declaration(&mut self, declaration: &VariableDeclaration) {
        let len = declaration.variables.len() as u64;
        if declaration.value == None {
            [..len].map(|_i| self.append(AssemblyItem::PushConstant(U256::zero())));
        };
        for (i, var) in declaration.variables.iter().enumerate() {
            if let IdentifierID::Declaration(id) = var.id {
                self.variable_stack_pos
                    .insert(id, self.stack_height - len + i as u64);
            } else {
                panic!()
            }
        }
    }

    fn exit_assignment(&mut self, assignment: &Assignment) {
        for var in assignment.variables.iter().rev() {
            if let IdentifierID::Declaration(id) = var.id {
                self.append(swap_n(self.variable_stack_depth(id) - 1));
                self.append(pop());
            } else {
                panic!()
            }
        }
    }

    fn visit_literal(&mut self, literal: &Literal) {
        self.append(AssemblyItem::PushConstant(U256::from(&literal.literal)));
    }

    fn visit_identifier(&mut self, identifier: &Identifier) {
        // Function name references are done in the parent.
        if let IdentifierID::Reference(id) = identifier.id {
            self.append(dup_n(self.variable_stack_depth(id)));
        }
    }

    fn visit_function_call(&mut self, fun_call: &FunctionCall) {
        let ret = if let IdentifierID::Reference(_) = fun_call.function.id {
            let r = self.new_label_id();
            self.append(AssemblyItem::LabelReference(r));
            Some(r)
        } else {
            None
        };

        fun_call
            .arguments
            .iter()
            .rev()
            .for_each(|i| self.visit_expression(i));

        match fun_call.function.id {
            IdentifierID::Reference(id) => {
                let function_info = self.function_info[&id].clone();
                self.jump_to(function_info.label_id);
                self.append(AssemblyItem::Label(ret.unwrap()));
                self.stack_height =
                    self.stack_height + function_info.returns - function_info.parameters - 1;
            }
            IdentifierID::BuiltinReference => {
                self.append(AssemblyItem::Opcode(evm_opcodes::builtin_to_opcode(
                    fun_call.function.name.as_str(),
                )));
            }
            _ => panic!(),
        }
    }

    fn visit_if(&mut self, ifs: &If) {
        self.visit_expression(&ifs.condition);
        self.append(iszero());
        let after = self.push_new_label();
        self.append(jumpi());
        self.visit_block(&ifs.body);
        self.append(after)
    }

    fn visit_switch(&mut self, _switch: &Switch) {
        // TODO
    }

    fn visit_for(&mut self, for_loop: &ForLoop) {
        // TODO implement: we cannot simply visit pre because the
        // block visitor would pop the variables
        assert!(for_loop.pre.statements.is_empty());

        let loop_start = self.new_label_id();
        let post = self.new_label_id();
        let done = self.new_label_id();

        self.append(AssemblyItem::Label(loop_start));

        self.visit_expression(&for_loop.condition);

        self.append(iszero());
        self.append(AssemblyItem::LabelReference(done));
        self.append(jumpi());

        self.loop_info.push(ForLoopInfo {
            post,
            done,
            stack_height: self.stack_height,
        });
        self.visit_block(&for_loop.body);

        self.append(AssemblyItem::Label(post));

        self.visit_block(&for_loop.post);

        self.jump_to(loop_start);
        self.append(AssemblyItem::Label(done));

        self.loop_info.pop();
    }

    fn visit_break(&mut self) {
        let stored_stack_height = self.stack_height;
        let ForLoopInfo {
            done, stack_height, ..
        } = *self.loop_info.last().unwrap();
        self.pop_until_stack_height(stack_height);
        self.jump_to(done);
        self.stack_height = stored_stack_height;
    }

    fn visit_continue(&mut self) {
        let stored_stack_height = self.stack_height;
        let ForLoopInfo {
            post, stack_height, ..
        } = *self.loop_info.last().unwrap();
        self.pop_until_stack_height(stack_height);
        self.jump_to(post);
        self.stack_height = stored_stack_height;
    }

    fn visit_leave(&mut self) {
        // TODO
    }
}
