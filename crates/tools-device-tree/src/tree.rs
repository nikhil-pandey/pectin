//! Apple DeviceTree records and packer edits from platform/device-tree/appledt.py.

use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const PLACEHOLDER: u32 = 1 << 31;
const NAME_SIZE: usize = 32;
const PROPERTY_HEADER: usize = NAME_SIZE + 4;

/// Property path to byte offset of the value and its unpadded length.
pub type Locations = BTreeMap<String, (usize, usize)>;

struct Property {
    name: String,
    value: Value,
}

// DT_PA through BA_PA in kernel/pack.py. Share one backing slice for zero-filled
// properties so discarded providers and overwritten values cost no expansion space.
const MAX_TREE_SIZE: usize = 0x4828_0000 - 0x4820_0000;

enum Value {
    Bytes(Vec<u8>),
    Placeholder(Vec<u8>),
    Zeroes(usize),
}

impl Value {
    fn bytes(&self) -> Option<&[u8]> {
        static ZEROES: [u8; MAX_TREE_SIZE] = [0; MAX_TREE_SIZE];
        match self {
            Self::Bytes(bytes) | Self::Placeholder(bytes) => Some(bytes),
            Self::Zeroes(len) => ZEROES.get(..*len),
        }
    }
}

#[derive(Default)]
struct Node {
    properties: Vec<Property>,
    children: Vec<String>,
}

pub struct DeviceTree {
    root: String,
    // Paths index the nodes. Only the ordered child and property lists determine wire order.
    nodes: BTreeMap<String, Node>,
}

fn read_word(input: &mut &[u8]) -> Result<u32, String> {
    let (word, rest) = input
        .split_first_chunk()
        .ok_or("Truncated device-tree word")?;
    *input = rest;
    Ok(u32::from_le_bytes(*word))
}

fn before_nul(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or_default()
}

fn read_name(bytes: &[u8]) -> Result<&str, String> {
    str::from_utf8(before_nul(bytes)).map_err(|_| "Invalid device-tree name".into())
}

impl Node {
    fn get(&self, name: &str) -> Option<&[u8]> {
        self.properties
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.value.bytes())
    }

    fn put(&mut self, property: Property) {
        // As in the Python dictionary, replacing a property preserves its original position.
        if let Some(old) = self.properties.iter_mut().find(|p| p.name == property.name) {
            *old = property;
        } else {
            self.properties.push(property);
        }
    }

    fn parse(input: &mut &[u8]) -> Result<(Self, u32), String> {
        let properties = read_word(input)?;
        let children = read_word(input)?;
        let mut node = Self::default();
        for _ in 0..properties {
            let (name, rest) = input
                .split_at_checked(NAME_SIZE)
                .ok_or("Truncated property name")?;
            *input = rest;
            let size = read_word(input)?;
            let len = (size & !PLACEHOLDER) as usize;
            let (padded, rest) = input
                .split_at_checked(len.next_multiple_of(4))
                .ok_or("Truncated property value")?;
            *input = rest;
            let value = padded[..len].to_vec();
            node.put(Property {
                name: read_name(name)?.into(),
                value: if size & PLACEHOLDER != 0 {
                    Value::Placeholder(value)
                } else {
                    Value::Bytes(value)
                },
            });
        }
        Ok((node, children))
    }
}

impl DeviceTree {
    pub fn parse(blob: &[u8]) -> Result<Self, String> {
        let mut input = blob;
        let mut tree = Self {
            root: String::new(),
            nodes: BTreeMap::new(),
        };
        // The stream is preorder. Track remaining children explicitly so a malformed
        // child count never controls a recursive call or an upfront allocation.
        let mut pending = vec![(String::new(), 1u32)];
        while let Some((parent, remaining)) = pending.last_mut() {
            if *remaining == 0 {
                pending.pop();
                continue;
            }
            *remaining -= 1;
            let (node, children) = Node::parse(&mut input)?;
            let name = read_name(node.get("name").unwrap_or(b"?"))?;
            let base = format!("{parent}/{name}");
            let mut path = base.clone();
            let mut ordinal = 1;
            while tree.contains(&path) {
                ordinal += 1;
                path = format!("{base}#{ordinal}");
            }
            if parent.is_empty() {
                tree.root = path.clone();
            } else {
                tree.nodes
                    .get_mut(parent)
                    .ok_or("Missing parent node")?
                    .children
                    .push(path.clone());
            }
            tree.nodes.insert(path.clone(), node);
            pending.push((path, children));
        }
        if input.iter().any(|&byte| byte != 0) {
            return Err(format!(
                "trailing data after device tree at {:#x}",
                blob.len() - input.len()
            ));
        }
        Ok(tree)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.nodes.contains_key(path)
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.nodes.keys().map(String::as_str)
    }

    pub fn children(&self, path: &str) -> Option<&[String]> {
        Some(&self.nodes.get(path)?.children)
    }

    pub fn get(&self, path: &str, name: &str) -> Option<&[u8]> {
        self.nodes.get(path)?.get(name)
    }

    /// The packer installs fresh nodes under arm-io, with the name first.
    pub fn replace_child(&mut self, parent: &str, name: &str) -> Result<String, String> {
        let path = format!("{parent}/{name}");
        let parent_node = self
            .nodes
            .get_mut(parent)
            .ok_or_else(|| format!("no device-tree node {parent}"))?;
        parent_node.children.push(path.clone());
        let mut child = Node::default();
        child.put(Property {
            name: "name".into(),
            value: Value::Bytes(format!("{name}\0").into_bytes()),
        });
        self.nodes.insert(path.clone(), child);
        Ok(path)
    }

    /// Both set and put in appledt.py create missing ancestors below the tree root.
    pub fn put(&mut self, path: &str, name: &str, value: impl AsRef<[u8]>) -> Result<(), String> {
        let mut missing = Vec::new();
        let mut current = path;
        while !self.contains(current) {
            let (parent, leaf) = current
                .rsplit_once('/')
                .ok_or_else(|| format!("no device-tree node {path}"))?;
            missing.push((parent, leaf));
            current = parent;
        }
        for (parent, leaf) in missing.into_iter().rev() {
            self.replace_child(parent, leaf)?;
        }
        self.nodes
            .get_mut(path)
            .ok_or("Missing device-tree node")?
            .put(Property {
                name: name.into(),
                value: Value::Bytes(value.as_ref().to_vec()),
            });
        Ok(())
    }

    pub fn put_u32(&mut self, path: &str, name: &str, value: u32) -> Result<(), String> {
        self.put(path, name, value.to_le_bytes())
    }

    pub fn put_u64(&mut self, path: &str, name: &str, value: u64) -> Result<(), String> {
        self.put(path, name, value.to_le_bytes())
    }

    pub fn remove(&mut self, path: &str, name: &str) {
        if let Some(node) = self.nodes.get_mut(path) {
            node.properties.retain(|p| p.name != name);
        }
    }

    /// Remove the subtree from both the serialization order and the path index.
    pub fn detach(&mut self, path: &str) -> Result<bool, String> {
        if !self.contains(path) {
            return Ok(false);
        }
        if path == self.root {
            return Err("Cannot remove the tree root".into());
        }
        let (parent, _) = path.rsplit_once('/').ok_or("Missing parent path")?;
        let parent = self.nodes.get_mut(parent).ok_or("Missing parent node")?;
        parent.children.retain(|child| child != path);
        let mut pending = vec![path.to_owned()];
        while let Some(current) = pending.pop() {
            if let Some(node) = self.nodes.remove(&current) {
                pending.extend(node.children);
            }
        }
        Ok(true)
    }

    /// Without syscfg or MAC sources, use the first zeroes/N alternative or omit the property.
    pub fn resolve_placeholders(&mut self) -> Result<(), String> {
        for node in self.nodes.values_mut() {
            let mut index = 0;
            while index < node.properties.len() {
                let property = &mut node.properties[index];
                if let Value::Placeholder(spec) = &property.value {
                    let Some(length) = zeroes_length(spec)? else {
                        node.properties.remove(index);
                        continue;
                    };
                    property.value = Value::Zeroes(length);
                }
                index += 1;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn serialize(&self) -> Result<Vec<u8>, String> {
        self.serialize_indexed().map(|(data, _)| data)
    }

    pub fn serialize_indexed(&self) -> Result<(Vec<u8>, Locations), String> {
        let mut data = Vec::new();
        let mut locations = Locations::new();
        let mut pending = vec![&self.root];
        while let Some(path) = pending.pop() {
            let node = self.nodes.get(path).ok_or("Missing device-tree node")?;
            for count in [node.properties.len(), node.children.len()] {
                let count = u32::try_from(count).map_err(|_| "Device-tree count overflow")?;
                data.extend_from_slice(&count.to_le_bytes());
            }
            if data.len() > MAX_TREE_SIZE {
                return Err("Device tree exceeds boot image slot".into());
            }
            for property in &node.properties {
                let name = &property.name;
                if name.len() >= NAME_SIZE {
                    return Err(format!("property name too long: {name}"));
                }
                let mut field = [0; NAME_SIZE];
                field[..name.len()].copy_from_slice(name.as_bytes());
                data.extend_from_slice(&field);
                let bytes = property
                    .value
                    .bytes()
                    .ok_or("Device-tree placeholder too large")?;
                let len = bytes.len();
                if len >= PLACEHOLDER as usize {
                    return Err(format!("property value too long: {name}"));
                }
                let size = len as u32
                    | if matches!(property.value, Value::Placeholder(_)) {
                        PLACEHOLDER
                    } else {
                        0
                    };
                data.extend_from_slice(&size.to_le_bytes());
                locations.insert(format!("{path}/{name}"), (data.len(), len));
                if data.len() + len > MAX_TREE_SIZE {
                    return Err("Device tree exceeds boot image slot".into());
                }
                data.extend_from_slice(bytes);
                data.resize(data.len().next_multiple_of(4), 0);
            }
            pending.extend(node.children.iter().rev());
        }
        Ok((data, locations))
    }
}

fn zeroes_length(value: &[u8]) -> Result<Option<usize>, String> {
    let spec = String::from_utf8_lossy(before_nul(value));
    for alternative in spec.split(',') {
        let (kind, argument) = alternative.split_once('/').unwrap_or((alternative, ""));
        if kind != "zeroes" {
            continue;
        }
        let length = parse_byte_count(argument)
            .ok_or_else(|| format!("Invalid zeroes length: {argument}"))?;
        return Ok(Some(length));
    }
    Ok(None)
}

/// ASCII spellings accepted by bytes(int(argument, 0)). The 26B131 tree uses hex.
fn parse_byte_count(argument: &str) -> Option<usize> {
    let text = argument.trim().to_ascii_lowercase();
    let number = text.strip_prefix(['+', '-']).unwrap_or(&text);
    let (digits, radix) = if let Some(hex) = number.strip_prefix("0x") {
        (hex, 16)
    } else if let Some(octal) = number.strip_prefix("0o") {
        (octal, 8)
    } else if let Some(binary) = number.strip_prefix("0b") {
        (binary, 2)
    } else {
        (number, 10)
    };
    // A single underscore may separate digits or immediately follow a base prefix.
    let digits = if radix == 10 {
        digits
    } else {
        digits.strip_prefix('_').unwrap_or(digits)
    };
    if digits.starts_with('+') || digits.split('_').any(str::is_empty) {
        return None;
    }
    let count = usize::from_str_radix(&digits.replace('_', ""), radix).ok()?;
    // Only zero may have a minus sign or an unprefixed leading zero.
    if count != 0 && (text.starts_with('-') || (radix == 10 && digits.starts_with('0'))) {
        return None;
    }
    Some(count)
}

/// Locate the property name Stage 1 shortens when the UART is silent (kernel/pack.py).
pub fn serial_device_offset(blob: &[u8], (value, len): (usize, usize)) -> Result<usize, String> {
    const ERROR: &str = "Invalid serial-device property layout";
    let offset = value.checked_sub(PROPERTY_HEADER).ok_or(ERROR)?;
    if !offset.is_multiple_of(4)
        || len != 4
        || !blob
            .get(offset..)
            .is_some_and(|bytes| bytes.starts_with(b"serial-device\0"))
    {
        return Err(ERROR.into());
    }
    Ok(offset)
}
