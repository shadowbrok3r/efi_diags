
#![no_main]
use uefi::{Status, prelude::*};

extern crate alloc;
use alloc::vec::Vec;

use anyhow::Result;
use ratatui::{
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};
 use uefi::proto::console;
 use uefi::mem::memory_map::MemoryMap as _; // bring trait for entries()
use core::ffi::c_void;

#[repr(C, packed)]
struct Rsdp20 {
    signature: [u8; 8],
    checksum: u8,
    oem_id: [u8; 6],
    revision: u8,
    rsdt_address: u32,
    length: u32,
    xsdt_address: u64,
    extended_checksum: u8,
    reserved: [u8; 3],
}

#[repr(C, packed)]
struct SdtHeader {
    signature: [u8; 4],
    length: u32,
    revision: u8,
    checksum: u8,
    oem_id: [u8; 6],
    oem_table_id: [u8; 8],
    oem_revision: u32,
    creator_id: u32,
    creator_revision: u32,
}

#[inline]
fn guid_from_bytes(bytes: [u8; 16]) -> uefi::Guid {
    unsafe { core::mem::transmute(bytes) }
}

fn read_var_and_log(lines: &mut Vec<Line<'static>>, vendor: uefi::Guid, name: &'static uefi::CStr16, desc: &str) -> Option<Vec<u8>> {
    let mut buf = [0u8; 512];
    match uefi::runtime::get_variable(name, &uefi::runtime::VariableVendor(vendor), &mut buf) {
        Ok((data, attrs)) => {
            lines.push(Line::from(format!("{}: {} bytes, attrs={:?}", desc, data.len(), attrs)));
            Some(data.to_vec())
        }
        Err(e) => {
            lines.push(Line::from(format!("{}: error: {:?}", desc, e.status())));
            None
        }
    }
}

fn collect_diagnostics() -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(Line::from("UEFI Diagnostics Utility (Rust)").style(Style::default().fg(Color::Yellow)));

    // MEMORY MAP
    lines.push(Line::from("--- Memory Map ---"));
    match uefi::boot::memory_map(uefi::boot::MemoryType::LOADER_DATA) {
        Ok(mmap) => {
            for d in mmap.entries() {
                lines.push(Line::from(format!(
                    "{:?} @ {:#x} ({} pages)",
                    d.ty, d.phys_start, d.page_count
                )));
            }
        }
        Err(_) => lines.push(Line::from("Failed to get memory map.")),
    }

    // NVRAM VARIABLES
    lines.push(Line::from("--- NVRAM Variables ---"));
    let efi_global_vendor: uefi::Guid = guid_from_bytes([0x61,0xDF,0xE4,0x8B, 0xCA,0x93, 0xD2,0x11, 0xAA,0x0D, 0x00,0xE0,0x98,0x03,0x2B,0x8C]);
    if let Some(data) = read_var_and_log(&mut lines, efi_global_vendor, uefi::cstr16!("SecureBoot"), "SecureBoot") {
        let enabled = data.first().copied().unwrap_or(0) != 0;
        lines.push(Line::from(format!("  enabled: {}", enabled)));
    }
    if let Some(data) = read_var_and_log(&mut lines, efi_global_vendor, uefi::cstr16!("BootCurrent"), "BootCurrent") {
        if data.len() >= 2 {
            let v = u16::from_le_bytes([data[0], data[1]]);
            lines.push(Line::from(format!("  value: Boot{:04X}", v)));
        }
    }
    if let Some(data) = read_var_and_log(&mut lines, efi_global_vendor, uefi::cstr16!("BootOrder"), "BootOrder") {
        let mut tmp = Vec::new();
        for chunk in data.chunks_exact(2) {
            let v = u16::from_le_bytes([chunk[0], chunk[1]]);
            tmp.push(Line::from(format!("  Boot{:04X}", v)));
        }
        lines.extend(tmp);
    }
    if let Some(data) = read_var_and_log(&mut lines, efi_global_vendor, uefi::cstr16!("BootNext"), "BootNext") {
        if data.len() >= 2 {
            let v = u16::from_le_bytes([data[0], data[1]]);
            lines.push(Line::from(format!("  value: Boot{:04X}", v)));
        }
    }

    // ACPI TABLES
    lines.push(Line::from("--- ACPI Tables ---"));
    unsafe {
        if let Some(st_nn) = uefi::table::system_table_raw() {
            let st = st_nn.as_ref();
            #[repr(C)]
            struct CfgEntryCompat { guid: uefi::Guid, address: *const c_void }
            let mut rsdp: *const Rsdp20 = core::ptr::null();
            let count = st.number_of_configuration_table_entries as usize;
            let base = st.configuration_table as *const CfgEntryCompat;
            for i in 0..count {
                let entry = &*base.add(i);
                if entry.guid == uefi::table::cfg::ACPI2_GUID || entry.guid == uefi::table::cfg::ACPI_GUID {
                    rsdp = entry.address.cast();
                    break;
                }
            }
            if !rsdp.is_null() {
                lines.push(Line::from(format!("RSDP @ {:#x}", rsdp as usize)));
                let xsdt_addr = (*rsdp).xsdt_address;
                let xsdt = xsdt_addr as *const SdtHeader;
                if !xsdt.is_null() {
                    let header = &*xsdt;
                    let oem_id = core::str::from_utf8_unchecked(&header.oem_id);
                    lines.push(Line::from(format!("XSDT at {:#x}, OEM ID: {}", xsdt as usize, oem_id)));
                    let hdr_size = core::mem::size_of::<SdtHeader>();
                    if (header.length as usize) >= hdr_size {
                        let entries = ((header.length as usize) - hdr_size) / 8;
                        let entry_ptr = (xsdt as usize + hdr_size) as *const u64;
                        for i in 0..entries {
                            let table_addr = *entry_ptr.add(i) as *const SdtHeader;
                            if !table_addr.is_null() {
                                let hdr = &*table_addr;
                                let sig_arr = hdr.signature;
                                let len_val = hdr.length;
                                let sig = core::str::from_utf8_unchecked(&sig_arr);
                                lines.push(Line::from(format!(
                                    "ACPI Table {} @ {:#x} (len {})",
                                    sig, table_addr as usize, len_val
                                )));
                            }
                        }
                    }
                }
            } else {
                lines.push(Line::from("ACPI RSDP not found."));
            }
        } else {
            lines.push(Line::from("System table unavailable."));
        }
    }
    

    // PCI DEVICES
    lines.push(Line::from("--- PCI Devices ---"));
    let pci_io_guid: uefi::Guid = guid_from_bytes([0x00,0xB2,0xF5,0x4C, 0xB8,0x68, 0xA5,0x4C, 0x9E,0xEC, 0xB2,0x3E,0x3F,0x50,0x02,0x9A]);
    if let Ok(handles) = uefi::boot::locate_handle_buffer(uefi::boot::SearchType::ByProtocol(&pci_io_guid)) {
        lines.push(Line::from(format!("PciIo handles: {}", handles.len())));
    } else {
        lines.push(Line::from("PciIo not found or unsupported in this firmware."));
    }

    lines.push(Line::from("Diagnostics complete."));
    lines
}

struct App {
    style: Style,
    lines: Vec<Line<'static>>,
    scroll: usize,
}

impl App {
    fn new(lines: Vec<Line<'static>>) -> Self {
        App {
            style: Style::default().bg(Color::Black).fg(Color::White),
            lines,
            scroll: 0,
        }
    }
    fn scroll_down(&mut self) {
        if self.scroll + 1 < self.lines.len() {
            self.scroll += 1;
        }
    }
    fn scroll_up(&mut self) {
        if self.scroll > 0 {
            self.scroll -= 1;
        }
    }
    fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        let height = area.height as usize;
        let start = self.scroll;
        let end = core::cmp::min(self.lines.len(), start + height - 2);
        let visible = self.lines[start..end].to_vec();
        let status = Paragraph::new(visible)
            .block(Block::default().borders(Borders::ALL).title("Diagnostics"))
            .style(self.style)
            .scroll((0, 0));
        frame.render_widget(status, area);
    }
}

fn create_ui() -> Result<(
    Terminal<ratatui_uefi::UefiOutputBackend>,
    terminput_uefi::UefiInputReader,
)> {
    let output_handle = uefi::boot::get_handle_for_protocol::<console::text::Output>()?;
    let output = uefi::boot::open_protocol_exclusive::<console::text::Output>(output_handle)?;

    let input_handle = uefi::boot::get_handle_for_protocol::<console::text::Input>()?;
    let input = uefi::boot::open_protocol_exclusive::<console::text::Input>(input_handle)?;

    let output_backend = ratatui_uefi::UefiOutputBackend::new(output);
    let terminal = Terminal::new(output_backend)?;

    let input_reader = terminput_uefi::UefiInputReader::new(input);

    Ok((terminal, input_reader))
}

fn run() -> Result<()> {
    let (mut terminal, mut input_reader) = create_ui()?;
    let lines = collect_diagnostics();
    let mut app = App::new(lines);

    terminal.clear()?;

    loop {
        terminal.draw(|frame| {
            app.render(frame);
        })?;

        if let Some(event) = input_reader.read_event()? {
            match event {
                terminput::Event::Key(terminput::KeyEvent { code: terminput::KeyCode::Char('q'), .. }) => break,
                terminput::Event::Key(terminput::KeyEvent { code: terminput::KeyCode::Down, .. }) => app.scroll_down(),
                terminput::Event::Key(terminput::KeyEvent { code: terminput::KeyCode::Up, .. }) => app.scroll_up(),
                _ => {}
            }
        }
    }

    Ok(())
}

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    match run() {
        Ok(()) => {}
        Err(e) => { let _ = uefi::println!("error: {:?}", e); }
    }
    Status::SUCCESS
}
