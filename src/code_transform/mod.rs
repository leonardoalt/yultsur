mod assembler;
mod code_transform;
mod evm_opcodes;

use visitor::ASTVisitor;
use yul::Block;

#[derive(Clone, Debug, PartialEq)]
pub struct U256 {
    data: [u64; 4],
}

impl U256 {
    pub fn from(_value: &String) -> U256 {
        // TODO
        U256::zero()
    }
    pub fn zero() -> U256 {
        U256 { data: [0, 0, 0, 0] }
    }
    pub fn to_compressed_big_endian(&self) -> Vec<u8> {
        // TODO
        vec![0]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AssemblyItem {
    Opcode(u8),
    PushConstant(U256),
    Label(u16),
    LabelReference(u16),
}

pub fn transform(ast: &Block) -> Vec<u8> {
    assembler::assemble(&transform_to_assembly(ast))
}

fn transform_to_assembly(ast: &Block) -> Vec<AssemblyItem> {
    let mut transform = code_transform::CodeTransform::new();
    transform.visit_block(ast);
    transform.take_items()
}

#[cfg(test)]
mod test {
    use crate::yul_parser::parse_block;

    use super::*;
    use dialect::EVMDialect;
    use resolver::resolve;

    fn parse(input: &str) -> Block {
        let mut ast = parse_block(input);
        resolve::<EVMDialect>(&mut ast);
        ast
    }
    #[test]
    fn empty_assembly() {
        let asm = transform_to_assembly(&parse("{}"));
        assert_eq!(asm, vec![]);
    }

    #[test]
    fn opcodes_assembly() {
        let asm = transform_to_assembly(&parse("{ pop(add(1, 2)) }"));
        assert_eq!(
            asm,
            vec![
                AssemblyItem::PushConstant(U256::from(&"1".to_string())),
                AssemblyItem::PushConstant(U256::from(&"2".to_string())),
                AssemblyItem::Opcode(0x01u8),
                AssemblyItem::Opcode(0x50u8),
            ]
        );
    }

    #[test]
    fn empty_bytecode() {
        let asm = transform(&parse("{}"));
        assert_eq!(asm, vec![]);
    }

    #[test]
    fn small_bytecode() {
        let asm = transform(&parse("{ let x := add(1, 2) sstore(7, x) }"));
        assert_eq!(asm, vec![96, 0, 96, 0, 1, 132, 96, 0, 85, 80]);
    }
}
