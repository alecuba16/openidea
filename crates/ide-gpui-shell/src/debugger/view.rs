//! Debug tool window extension views (D3): the Memory View (DAP
//! `readMemory`) and the Disassembly view (DAP `disassemble`), the
//! reference's per-session tabs of the Debug tool window
//! (DebugToolWindow.tsx:379-380). Model-first: the pure halves
//! (`MemoryViewEntry`, `DisassemblyEntry`) mirror memoryViewState.ts and
//! disassemblyState.ts and unit-test without a window; the host reads
//! hop through the runtime and fold back, the run pane's pattern.

use ide_dap::{Instruction, MemoryBlock};

/// The bytes one memory page reads (MemoryViewPane's PAGE_BYTES, bytes.ts).
pub const PAGE_BYTES: u32 = 256;
/// Instructions read ahead of the program counter (adapters that cannot
/// go back start at it; disassemblyState.ts BEFORE).
pub const DISASM_BEFORE: u32 = 32;
/// Instructions one read asks for (disassemblyState.ts COUNT).
pub const DISASM_COUNT: u32 = 128;

/// One session's Memory View (memoryViewState.ts `MemoryViewEntry`):
/// the expression in the address field, the DAP memory reference pages
/// are read relative to, the page offset and the last block read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryViewEntry {
    /// What the address field shows.
    pub expression: String,
    /// The memory reference pages are read relative to.
    pub reference: Option<String>,
    /// The reference's own address once known, the byte the view marks.
    pub target: Option<u64>,
    /// Offset from the reference of the page shown; it starts a row.
    pub start: i64,
    pub block: Option<MemoryBlock>,
    pub error: Option<String>,
    pub loading: bool,
}

impl MemoryViewEntry {
    /// Shows the memory at `reference` (showMemoryAt): references written
    /// as addresses (lldb-dap, CodeLLDB, cppdbg, GDB) need no read to
    /// align the page, so the row offset folds in up front.
    pub fn show_at(&mut self, reference: &str, expression: &str) {
        let target = parse_address(reference);
        self.expression = expression.to_string();
        self.reference = Some(reference.to_string());
        self.target = target;
        self.start = target.map(|t| -(row_offset(t) as i64)).unwrap_or(0);
        self.block = None;
        self.error = None;
    }
}

/// One session's Disassembly view (disassemblyState.ts
/// `DisassemblyEntry`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisassemblyEntry {
    pub instructions: Vec<Instruction>,
    /// The instruction pointer the last read was for.
    pub reference: Option<String>,
    pub error: Option<String>,
    pub loading: bool,
}

/// Whether `text` is an address and which (bytes.ts `parseAddress`):
/// `0x7ffd5c4a` and `7ffd5c4a`, decimal too.
pub fn parse_address(text: &str) -> Option<u64> {
    let t = text.trim();
    let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"));
    match hex {
        Some(h) if !h.is_empty() => u64::from_str_radix(h, 16).ok(),
        Some(_) => None,
        None if t.is_empty() => None,
        None => t.parse::<u64>().ok().or_else(|| u64::from_str_radix(t, 16).ok()),
    }
}

/// Bytes per row (bytes.ts ROW_BYTES: 16).
pub const ROW_BYTES: u64 = 16;

/// The offset of `address` from the start of its row (bytes.ts
/// `rowOffset`), so a page read lands on a row boundary.
pub fn row_offset(address: u64) -> u64 {
    address % ROW_BYTES
}

/// Whether two address strings name the same byte (`0x00401000` and
/// `0x401000`, disassemblyState.ts `sameAddress`).
pub fn same_address(a: &str, b: &str) -> bool {
    match (parse_address(a), parse_address(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// One hex byte, `XX` (bytes.ts `hexByte`).
pub fn hex_byte(byte: u8) -> String {
    format!("{byte:02X}")
}

/// The ASCII column's char for a byte: `.` for control and unreadable
/// ones (bytes.ts `asciiChar`).
pub fn ascii_char(byte: Option<u8>) -> String {
    match byte {
        Some(b @ 0x20..=0x7E) => (b as char).to_string(),
        _ => ".".into(),
    }
}

/// An address as the address column writes it (bytes.ts
/// `formatAddress`): `0x` plus `width` hex digits.
pub fn format_address(address: u64, width: usize) -> String {
    format!("0x{address:0width$X}")
}

/// The address column's width: 16 digits once any row is above 32 bits
/// (bytes.ts `addressWidth`).
pub fn address_width(rows: &[u64]) -> usize {
    if rows.iter().any(|a| *a > 0xFFFF_FFFF) { 16 } else { 8 }
}

/// The block's rows: the address of each row (row 1 is the block start
/// rounded down, extra rows cover the unreadable tail) and its bytes
/// (None for an unreadable one), bytes.ts `memoryRows`.
pub struct MemoryRow {
    pub address: u64,
    /// 16 slots; None is an unreadable byte.
    pub bytes: Vec<Option<u8>>,
}

pub fn memory_rows(block: &MemoryBlock) -> Vec<MemoryRow> {
    let Some(start) = parse_address(&block.address) else { return Vec::new() };
    let total = block.data.len() as u64 + u64::from(block.unreadable_bytes);
    let mut rows = Vec::new();
    let mut offset = 0u64;
    while offset < total {
        let address = start + offset;
        let mut bytes = Vec::with_capacity(ROW_BYTES as usize);
        for i in 0..ROW_BYTES {
            let pos = offset + i;
            let byte = if pos < block.data.len() as u64 { block.data.get(pos as usize).copied() } else { None };
            bytes.push(byte);
        }
        rows.push(MemoryRow { address, bytes });
        offset += ROW_BYTES;
    }
    rows
}

/// `488b45d8` (GDB) or `48 8b 45 d8` (lldb-dap) as `48 8B 45 D8`
/// (DisassemblyPane.tsx `spacedBytes`).
pub fn spaced_bytes(hex: &str) -> String {
    let compact: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = String::new();
    for (i, c) in compact.to_uppercase().chars().enumerate() {
        if i > 0 && i % 2 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The instruction with its mnemonic padded to one width (lldb-dap pads
/// each instruction differently; DisassemblyPane.tsx
/// `instructionText`).
pub fn instruction_text(text: &str) -> String {
    let trimmed = text.trim();
    match trimmed.split_once(char::is_whitespace) {
        Some((mnemonic, rest)) => format!("{:<7} {}", mnemonic, rest.trim()),
        None => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_decimal_addresses() {
        assert_eq!(parse_address("0x7ffd5c4a"), Some(0x7FFD5C4A));
        assert_eq!(parse_address("7ffd5c4a"), Some(0x7FFD5C4A));
        assert_eq!(parse_address("4096"), Some(4096));
        assert_eq!(parse_address("not one"), None);
        assert_eq!(parse_address(""), None);
    }

    #[test]
    fn same_address_ignores_padding() {
        assert!(same_address("0x00401000", "0x401000"));
        assert!(!same_address("0x401000", "0x401004"));
        assert!(same_address("label", "label"));
    }

    #[test]
    fn rows_chunk_from_the_block_start_and_mark_unreadable() {
        // memoryView/bytes.ts:36: rows start at the block's own address,
        // unreadable bytes are nulls after the data.
        let block = MemoryBlock { address: "0x1003".into(), data: vec![0x48, 0x8B], unreadable_bytes: 2 };
        let rows = memory_rows(&block);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].address, 0x1003);
        assert_eq!(rows[0].bytes[0], Some(0x48));
        assert_eq!(rows[0].bytes[1], Some(0x8B));
        assert_eq!(rows[0].bytes[2], None, "unreadable tail");
        assert_eq!(rows[0].bytes[15], None, "past the end stays null");
    }

    #[test]
    fn hex_and_ascii_columns_match_the_reference() {
        assert_eq!(hex_byte(0x0A), "0A");
        assert_eq!(ascii_char(Some(b'A')), "A");
        assert_eq!(ascii_char(Some(0x01)), ".");
        assert_eq!(ascii_char(None), ".");
        assert_eq!(format_address(0x401000, 8), "0x00401000");
        assert_eq!(address_width(&[0x1000, 0x1_0000_0000]), 16);
        assert_eq!(address_width(&[0x1000]), 8);
    }

    #[test]
    fn spaced_bytes_uppercase_pairs() {
        assert_eq!(spaced_bytes("488b45d8"), "48 8B 45 D8");
        assert_eq!(spaced_bytes("48 8b 45 d8"), "48 8B 45 D8");
        assert_eq!(spaced_bytes(""), "");
    }

    #[test]
    fn instruction_text_pads_the_mnemonic() {
        assert_eq!(instruction_text("mov         -0x28(%rbp),%rax"), "mov     -0x28(%rbp),%rax");
        assert_eq!(instruction_text("  ldur x1, [x29, #-0x8]"), "ldur    x1, [x29, #-0x8]");
        assert_eq!(instruction_text("nop"), "nop");
    }

    #[test]
    fn show_at_aligns_the_page_to_a_row() {
        let mut entry = MemoryViewEntry::default();
        entry.show_at("0x1003", "&buffer[0]");
        assert_eq!(entry.target, Some(0x1003));
        assert_eq!(entry.start, -3);
        // A non-address reference reads from offset 0 first.
        entry.show_at("ref-42", "buf");
        assert_eq!(entry.target, None);
        assert_eq!(entry.start, 0);
    }
}
