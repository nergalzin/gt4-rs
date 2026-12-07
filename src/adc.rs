//! The menus' compiled scripts (`.adc`, "ADCH"): bytecode versions 5 (Gran Turismo 4) and 7 (the Online Public Beta and
//! the games built on it, Spec II among them). See docs/ADC.md for the layout.

use crate::{Result, fmt_err, u32le};
use std::rc::Rc;

/// The opcodes by number (version 5's 0 to 36 in the order the game's loader numbers them, then version 7's three).
pub mod op {
    pub const ARRAY_PUSH: u8 = 0;
    pub const ASSIGN: u8 = 1;
    pub const ATTRIBUTE_DEFINE: u8 = 2;
    pub const ATTRIBUTE_PUSH: u8 = 3;
    pub const BINARY_ASSIGN_OPERATOR: u8 = 4;
    pub const BINARY_OPERATOR: u8 = 5;
    pub const CALL: u8 = 6;
    pub const CLASS_DEFINE: u8 = 7;
    pub const EVAL: u8 = 8;
    pub const FLOAT_CONST: u8 = 9;
    pub const FUNCTION_DEFINE: u8 = 10;
    pub const IMPORT: u8 = 11;
    pub const INT_CONST: u8 = 12;
    pub const JUMP: u8 = 13;
    pub const JUMP_NOT_ZERO: u8 = 14;
    pub const JUMP_ZERO: u8 = 15;
    pub const LIST_ASSIGN: u8 = 16;
    pub const LOCAL_DEFINE: u8 = 17;
    pub const LOGICAL_AND: u8 = 18;
    pub const LOGICAL_OR: u8 = 19;
    pub const METHOD_DEFINE: u8 = 20;
    pub const MODULE_DEFINE: u8 = 21;
    pub const NIL_CONST: u8 = 22;
    pub const NOP: u8 = 23;
    pub const POP: u8 = 24;
    pub const PRINT: u8 = 25;
    pub const REQUIRE: u8 = 26;
    pub const SET_STATE: u8 = 27;
    pub const STATIC_DEFINE: u8 = 28;
    pub const STRING_CONST: u8 = 29;
    pub const STRING_PUSH: u8 = 30;
    pub const THROW: u8 = 31;
    pub const TRY_CATCH: u8 = 32;
    pub const UNARY_ASSIGN_OPERATOR: u8 = 33;
    pub const UNARY_OPERATOR: u8 = 34;
    pub const UNDEF: u8 = 35;
    pub const VARIABLE_PUSH: u8 = 36;
    pub const ATTRIBUTE_EVAL: u8 = 37;
    pub const VARIABLE_EVAL: u8 = 38;
    pub const SOURCE_FILE: u8 = 39;
}

pub const NAMES: [&str; 40] = [
    "ARRAY_PUSH",
    "ASSIGN",
    "ATTRIBUTE_DEFINE",
    "ATTRIBUTE_PUSH",
    "BINARY_ASSIGN_OPERATOR",
    "BINARY_OPERATOR",
    "CALL",
    "CLASS_DEFINE",
    "EVAL",
    "FLOAT_CONST",
    "FUNCTION_DEFINE",
    "IMPORT",
    "INT_CONST",
    "JUMP",
    "JUMP_NOT_ZERO",
    "JUMP_ZERO",
    "LIST_ASSIGN",
    "LOCAL_DEFINE",
    "LOGICAL_AND",
    "LOGICAL_OR",
    "METHOD_DEFINE",
    "MODULE_DEFINE",
    "NIL_CONST",
    "NOP",
    "POP",
    "PRINT",
    "REQUIRE",
    "SET_STATE",
    "STATIC_DEFINE",
    "STRING_CONST",
    "STRING_PUSH",
    "THROW",
    "TRY_CATCH",
    "UNARY_ASSIGN_OPERATOR",
    "UNARY_OPERATOR",
    "UNDEF",
    "VARIABLE_PUSH",
    // version 7's own
    "ATTRIBUTE_EVAL",
    "VARIABLE_EVAL",
    "SOURCE_FILE",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    None,
    Word(u32),
    Byte(u8),
    Float(f32),
    Name(String),
    Path(Vec<String>),
    /// A function or method: its name and body.
    Body(String, Rc<Code>),
    /// A class: its name and its base's path.
    Class(String, Vec<String>),
    /// An import: the module's path and the name taken from it.
    Import(Vec<String>, String),
    /// A local: its name and slot.
    Local(String, u32),
    /// A variable: its path and slot.
    Variable(Vec<String>, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instruction {
    pub line: u32,
    pub op: u8,
    pub operand: Operand,
}

impl Instruction {
    pub fn name(&self) -> &'static str {
        NAMES.get(self.op as usize).copied().unwrap_or("?")
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Code {
    pub source: String,
    pub parameters: Vec<String>,
    pub variables: u32,
    pub stack: u32,
    pub instructions: Vec<Instruction>,
}

#[derive(Debug)]
pub struct Script {
    pub version: u32,
    pub code: Code,
}

struct Reader<'a> {
    d: &'a [u8],
    o: usize,
}

const MAX_NAMES: u32 = 64;
const MAX_DEPTH: u32 = 32;
const MAX_INSTRUCTIONS: u32 = 1 << 20;

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        let b = *self.d.get(self.o).ok_or_else(|| crate::Error::Format("ADCH: unexpected end".into()))?;
        self.o += 1;
        Ok(b)
    }
    fn word(&mut self) -> Result<u32> {
        let v = u32le(self.d, self.o)?;
        self.o += 4;
        Ok(v)
    }
    /// A name or string: u16 length, the bytes.
    fn name(&mut self) -> Result<String> {
        let n = self.byte()? as usize | (self.byte()? as usize) << 8;
        let Some(b) = self.d.get(self.o..self.o + n) else { return fmt_err("ADCH: name past the end") };
        self.o += n;
        // (the names are the program's text; bytes that are no UTF-8 are kept one to a character)
        Ok(match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => b.iter().map(|&c| c as char).collect(),
        })
    }
    fn names(&mut self) -> Result<Vec<String>> {
        let n = self.word()?;
        if n > MAX_NAMES {
            return fmt_err("ADCH: too many names");
        }
        (0..n).map(|_| self.name()).collect()
    }
    fn code(&mut self, depth: u32, version: u32) -> Result<Code> {
        if depth > MAX_DEPTH {
            return fmt_err("ADCH: functions nested too deep");
        }
        let source = self.name()?;
        let parameters = self.names()?;
        let (variables, stack, count) = (self.word()?, self.word()?, self.word()?);
        if count > MAX_INSTRUCTIONS {
            return fmt_err("ADCH: bad instruction count");
        }
        let limit = if version >= 7 { NAMES.len() } else { 37 } as u8;
        let mut instructions = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let line = self.word()?;
            let op = self.byte()?;
            if op >= limit {
                return fmt_err(format!("ADCH: unknown instruction {op} for version {version}"));
            }
            use Operand::*;
            let operand = match op {
                // ASSIGN, EVAL, NIL_CONST, NOP, POP, REQUIRE, THROW
                1 | 8 | 22 | 23 | 24 | 26 | 31 => None,
                // ARRAY_PUSH, CALL, INT_CONST, JUMP*, LIST_ASSIGN, LOGICAL_*, PRINT, STRING_PUSH, TRY_CATCH
                0 | 6 | 12 | 13 | 14 | 15 | 16 | 18 | 19 | 25 | 30 | 32 => Word(self.word()?),
                // ATTRIBUTE_DEFINE, BINARY_*, STATIC_DEFINE, STRING_CONST, UNARY_*
                2 | 4 | 5 | 28 | 29 | 33 | 34 => Name(self.name()?),
                // ATTRIBUTE_PUSH: a name in version 5, a path in version 7
                3 if version < 7 => Name(self.name()?),
                3 | 37 => Path(self.names()?),
                9 => Float(f32::from_bits(self.word()?)),
                10 | 20 => {
                    let n = self.name()?;
                    Body(n, Rc::new(self.code(depth + 1, version)?))
                }
                7 => {
                    let n = self.name()?;
                    Class(n, self.names()?)
                }
                11 => {
                    let p = self.names()?;
                    Import(p, self.name()?)
                }
                17 => {
                    let n = self.name()?;
                    Local(n, self.word()?)
                }
                21 | 35 => Path(self.names()?),
                27 => Byte(self.byte()?),
                36 | 38 => {
                    let p = self.names()?;
                    Variable(p, self.word()?)
                }
                39 => Name(self.name()?),
                _ => return fmt_err("ADCH: unknown instruction"),
            };
            instructions.push(Instruction { line, op, operand });
        }
        Ok(Code { source, parameters, variables, stack, instructions })
    }
}

impl Script {
    /// "ADCH", three digits, a zero byte: the version, 0 when the bytes are no script.
    pub fn version_of(d: &[u8]) -> u32 {
        if d.len() < 8 || &d[..4] != b"ADCH" {
            return 0;
        }
        let mut v = 0;
        for &c in &d[4..7] {
            if !c.is_ascii_digit() {
                return 0;
            }
            v = v * 10 + (c - b'0') as u32;
        }
        v
    }

    pub fn readable(version: u32) -> bool {
        version == 5 || version == 7
    }

    pub fn parse(file: &[u8]) -> Result<Script> {
        let version = Self::version_of(file);
        if version == 0 {
            return fmt_err("not an ADCH script");
        }
        if !Self::readable(version) {
            return fmt_err(format!("ADCH: bytecode version {version} is not read"));
        }
        let mut r = Reader { d: file, o: 8 };
        let code = r.code(0, version)?;
        if r.o != file.len() {
            return fmt_err("ADCH: data after the code");
        }
        Ok(Script { version, code })
    }
}

impl Code {
    /// Instructions and functions below this block, itself counted.
    pub fn totals(&self) -> (usize, usize) {
        let (mut ins, mut funcs) = (self.instructions.len(), 0);
        for i in &self.instructions {
            if let Operand::Body(_, b) = &i.operand {
                let (a, f) = b.totals();
                ins += a;
                funcs += f + 1;
            }
        }
        (ins, funcs)
    }

    /// A listing, one instruction per line, nested bodies indented.
    pub fn disassemble(&self, indent: usize) -> String {
        use std::fmt::Write;
        let pad = "  ".repeat(indent);
        let mut out = format!(
            "{pad}; {}  ({})  variables {}, stack {}\n",
            self.source,
            self.parameters.join(", "),
            self.variables,
            self.stack
        );
        for (n, i) in self.instructions.iter().enumerate() {
            let _ = write!(out, "{pad}{n:4}  {:5}  {:<22}", i.line, i.name());
            match &i.operand {
                Operand::None => {}
                Operand::Word(w) => {
                    let _ = write!(out, " {w}");
                }
                Operand::Byte(b) => {
                    let _ = write!(out, " {b}");
                }
                Operand::Float(f) => {
                    let _ = write!(out, " {f}");
                }
                Operand::Name(s) if i.op == 29 => {
                    let _ = write!(out, " {s:?}");
                }
                Operand::Name(s) => {
                    let _ = write!(out, " {s}");
                }
                Operand::Path(p) => {
                    let _ = write!(out, " {}", p.join(" "));
                }
                Operand::Body(n, _) => {
                    let _ = write!(out, " {n}");
                }
                Operand::Class(n, base) => {
                    let _ = write!(out, " {n} : {}", base.join(" "));
                }
                Operand::Import(p, n) => {
                    let _ = write!(out, " {} : {n}", p.join(" "));
                }
                Operand::Local(n, s) => {
                    let _ = write!(out, " {n} {s}");
                }
                Operand::Variable(p, s) => {
                    let _ = write!(out, " {} {s}", p.join(" "));
                }
            }
            out.push('\n');
            if let Operand::Body(_, b) = &i.operand {
                out.push_str(&b.disassemble(indent + 2));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u16).to_le_bytes().to_vec();
        v.extend(s.as_bytes());
        v
    }

    /// A version `v` script: one block of `ops` (line, opcode, operand bytes).
    fn script(v: u8, ops: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut d = format!("ADCH0{}{}\0", if v >= 10 { 1 } else { 0 }, v % 10).into_bytes();
        d.truncate(7);
        d.push(0);
        d.extend(name("t.ad"));
        d.extend(0u32.to_le_bytes()); // parameters
        d.extend(1u32.to_le_bytes()); // variables
        d.extend(2u32.to_le_bytes()); // stack
        d.extend((ops.len() as u32).to_le_bytes());
        for (op, operand) in ops {
            d.extend(1u32.to_le_bytes());
            d.push(*op);
            d.extend(operand);
        }
        d
    }

    #[test]
    fn version_five_reads_and_names() {
        let s = Script::parse(&script(5, &[(12, 7u32.to_le_bytes().to_vec()), (24, vec![])])).unwrap();
        assert_eq!(s.code.instructions[0].operand, Operand::Word(7));
        assert_eq!(s.code.instructions[0].name(), "INT_CONST");
    }

    #[test]
    fn version_five_refuses_version_seven_opcodes() {
        assert!(Script::parse(&script(5, &[(38, vec![])])).is_err());
    }

    #[test]
    fn version_seven_attribute_is_a_path() {
        let mut op = 1u32.to_le_bytes().to_vec();
        op.extend(name("size"));
        let s = Script::parse(&script(7, &[(37, op.clone()), (3, op)])).unwrap();
        assert_eq!(s.code.instructions[0].operand, Operand::Path(vec!["size".into()]));
        assert_eq!(s.code.instructions[1].operand, Operand::Path(vec!["size".into()]));
        assert_eq!(s.code.instructions[0].name(), "ATTRIBUTE_EVAL");
    }

    #[test]
    fn trailing_bytes_and_other_versions_fail() {
        let mut d = script(7, &[(23, vec![])]);
        d.push(0);
        assert!(Script::parse(&d).is_err());
        assert!(Script::parse(&script(3, &[])).is_err());
    }
}
