#![no_std]
#![no_main]
#![feature(uefi_std)]

extern crate alloc;
use alloc::vec;

use anyhow::Result;
use ratatui::{
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};
// Use uefi 0.35 under an alias to avoid conflicting with the main crate's 0.28.
use uefi035 as uefi;
use uefi::proto::console;

struct App { style: Style }
impl App {
    fn new() -> Self { Self { style: Style::default().bg(Color::Black).fg(Color::White) } }
    fn rotate_styles(&mut self) {
        self.style.fg = Some(match self.style.fg { Some(Color::White) => Color::Red, Some(Color::Red) => Color::Blue, Some(Color::Blue) => Color::Green, Some(Color::Green) => Color::Yellow, _ => Color::White });
    }
    fn render(&self, frame: &mut Frame) {
        let lines = vec![
            Line::from("UEFI Diagnostics UI").style(self.style),
            Line::from("Press 'q' to exit."),
            Line::from("Press DOWN to rotate style."),
        ];
        let status = Paragraph::new(lines).block(Block::default().borders(Borders::ALL).title("Status")).centered();
        frame.render_widget(status, frame.area());
    }
}

fn setup_uefi_crate() {
    let system_table = std::os::uefi::env::system_table();
    let image_handle = std::os::uefi::env::image_handle();
    unsafe {
        uefi::table::set_system_table(system_table.as_ptr().cast());
        let ih = uefi::Handle::from_ptr(image_handle.as_ptr().cast()).unwrap();
        uefi::boot::set_image_handle(ih);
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
    let mut app = App::new();

    terminal.clear()?;

    loop {
        terminal.draw(|frame| { app.render(frame); })?;
        if let Some(event) = input_reader.read_event()? {
            match event {
                terminput::Event::Key(terminput::KeyEvent { code: terminput::KeyCode::Char('q'), .. }) => break,
                terminput::Event::Key(terminput::KeyEvent { code: terminput::KeyCode::Down, .. }) => { app.rotate_styles(); }
                _ => {}
            }
        }
    }

    Ok(())
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = uefi::println!("panic: {:?}", info);
    loop {}
}

#[uefi::entry]
fn main() -> uefi::Status {
    setup_uefi_crate();
    match run() {
        Ok(()) => {}
        Err(e) => { let _ = uefi::println!("error: {:?}", e); }
    }
    uefi::Status::SUCCESS
}
