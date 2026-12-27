//! WGSL compiled ahead of time: [`CompiledShaders`].
//!
//! A shader's WGSL depends on its generated source, its macro values and the
//! modules it imports, and on nothing of the device it runs on. So one run can
//! keep what it compiled ([`ShaderLibrary::record_compiled`]) and the next,
//! or a web page, start from that ([`ShaderLibrary::use_compiled`]).
//!
//! An entry is looked up by a hash of all of those inputs. One that changed
//! since is simply not found, and compiled from source: a stale file costs
//! time, never a wrong picture.
//!
//! [`ShaderLibrary::record_compiled`]: crate::ShaderLibrary::record_compiled
//! [`ShaderLibrary::use_compiled`]: crate::ShaderLibrary::use_compiled

use std::collections::{BTreeMap, HashMap};

/// The first bytes of the file, with its version.
const MAGIC: &[u8; 8] = b"WXSLWG01";

/// WGSL texts by the hash of what they were compiled from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompiledShaders {
    entries: BTreeMap<u64, String>,
}

impl CompiledShaders {
    /// How many shaders it holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Add `other`'s shaders, e.g. those of another scene.
    pub fn merge(&mut self, other: CompiledShaders) {
        self.entries.extend(other.entries);
    }

    pub(crate) fn insert(&mut self, key: u64, wgsl: String) {
        self.entries.insert(key, wgsl);
    }

    pub(crate) fn get(&self, key: u64) -> Option<&str> {
        self.entries.get(&key).map(String::as_str)
    }

    /// As a file.
    ///
    /// Shaders of one library mostly share their declarations, so each
    /// distinct one is written once and a shader is a list of them.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut pieces: Vec<&str> = Vec::new();
        let mut known: HashMap<&str, u32> = HashMap::new();
        let mut lists = Vec::new();
        for (key, wgsl) in &self.entries {
            let list: Vec<u32> = declarations(wgsl)
                .map(|piece| {
                    *known.entry(piece).or_insert_with(|| {
                        pieces.push(piece);
                        pieces.len() as u32 - 1
                    })
                })
                .collect();
            lists.push((key, list));
        }
        let mut bytes = MAGIC.to_vec();
        let put = |bytes: &mut Vec<u8>, value: usize| {
            bytes.extend_from_slice(&(value as u32).to_le_bytes());
        };
        put(&mut bytes, pieces.len());
        for piece in pieces {
            put(&mut bytes, piece.len());
            bytes.extend_from_slice(piece.as_bytes());
        }
        put(&mut bytes, lists.len());
        for (key, list) in lists {
            bytes.extend_from_slice(&key.to_le_bytes());
            put(&mut bytes, list.len());
            for piece in list {
                put(&mut bytes, piece as usize);
            }
        }
        bytes
    }

    /// Read a file [`CompiledShaders::to_bytes`] wrote, or `None` for one
    /// that is not, is cut short, or is of another version.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(MAGIC)?;
        fn take<'a>(rest: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
            let (taken, left) = rest.split_at_checked(count)?;
            *rest = left;
            Some(taken)
        }
        fn number(rest: &mut &[u8]) -> Option<usize> {
            let bytes = take(rest, 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(bytes) as usize)
        }
        // Collected without a capacity: a count is not to be trusted.
        let pieces = (0..number(&mut rest)?)
            .map(|_| {
                let length = number(&mut rest)?;
                std::str::from_utf8(take(&mut rest, length)?).ok()
            })
            .collect::<Option<Vec<_>>>()?;
        let entries = (0..number(&mut rest)?)
            .map(|_| {
                let key = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
                let wgsl = (0..number(&mut rest)?)
                    .map(|_| pieces.get(number(&mut rest)?).copied())
                    .collect::<Option<String>>()?;
                Some((key, wgsl))
            })
            .collect::<Option<_>>()?;
        rest.is_empty().then_some(CompiledShaders { entries })
    }
}

/// `wgsl` cut after each line that starts with a closing brace: about one
/// piece per function or struct. Joined, the pieces are the text again.
fn declarations(wgsl: &str) -> impl Iterator<Item = &str> {
    let mut rest = wgsl;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest
            .find("\n}")
            .and_then(|at| Some(at + 1 + rest[at + 1..].find('\n')? + 1))
            .unwrap_or(rest.len());
        let (piece, left) = rest.split_at(end);
        rest = left;
        Some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> CompiledShaders {
        let mut shaders = CompiledShaders::default();
        let shared = "struct A {\n  x: f32,\n}\n\nfn long() -> f32 {\n  return 1.0;\n}\n";
        shaders.insert(7, format!("{shared}fn a() {{\n}}"));
        shaders.insert(9, format!("{shared}\nfn b() {{\n}}\n// é"));
        shaders.insert(11, String::new());
        shaders
    }

    #[test]
    fn a_file_reads_back_and_shares_declarations() {
        let shaders = some();
        let bytes = shaders.to_bytes();
        assert_eq!(CompiledShaders::from_bytes(&bytes), Some(shaders));
        let twice = bytes.windows(9).filter(|at| at == b"fn long()").count();
        assert_eq!(twice, 1, "a shared declaration is written once");
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let bytes = some().to_bytes();
        for length in 0..bytes.len() {
            assert_eq!(CompiledShaders::from_bytes(&bytes[..length]), None);
        }
        let mut other = bytes.clone();
        other[7] = b'9';
        assert_eq!(CompiledShaders::from_bytes(&other), None);
        let mut long = bytes;
        long.push(0);
        assert_eq!(CompiledShaders::from_bytes(&long), None);
    }
}
