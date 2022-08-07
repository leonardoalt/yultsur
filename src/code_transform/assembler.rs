use code_transform::evm_opcodes;
use code_transform::AssemblyItem;
use std::collections::HashMap;

fn push_n(n: u64) -> AssemblyItem {
    AssemblyItem::Opcode(evm_opcodes::push_n(n))
}

fn encode(i: &AssemblyItem, label_positions: Option<&HashMap<u16, u16>>) -> Vec<u8> {
    match i {
        AssemblyItem::Opcode(c) => vec![*c],
        AssemblyItem::PushConstant(value) => {
            let mut v = value.to_compressed_big_endian();
            let len = v.len() as u64;
            let mut result = encode(&push_n(len), None);
            result.append(&mut v);
            result
        }
        AssemblyItem::Label(_) => encode(&AssemblyItem::Opcode(evm_opcodes::jumpdest()), None),
        AssemblyItem::LabelReference(id) => {
            let p = label_positions.map_or(0, |positions| positions[id]);
            let mut result = encode(&push_n(2), None);
            result.push((p >> 8) as u8);
            result.push((p & 0xff) as u8);
            result
        }
    }
}

fn item_length(i: &AssemblyItem) -> u16 {
    encode(i, None).len() as u16
}

pub fn assemble(assembly: &[AssemblyItem]) -> Vec<u8> {
    let mut label_positions = HashMap::<u16, u16>::new();
    let mut pos = 0;
    for i in assembly {
        if let AssemblyItem::Label(id) = i {
            label_positions.insert(*id, pos);
        }
        pos += item_length(i)
    }
    assembly
        .iter()
        .map(|i| encode(i, Some(&label_positions)))
        .flatten()
        .collect()
}
