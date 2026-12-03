// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

// shortcut: a step 0 placeholder that only proves Slint and the bundled SQLite build for x64 and ARM64; the Slint
// trial (step 1 of docs/RUST-PORT.md) replaces it.

slint::slint! {
    #[edition = "1.19"]
    export component MainWindow inherits Window {
        title: "Dayflower";
        in property <string> status;
        Text { text: status; }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sqlite: String = rusqlite::Connection::open_in_memory()?.query_row(
        "SELECT sqlite_version()",
        [],
        |row| row.get(0),
    )?;
    let window = MainWindow::new()?;
    window.set_status(format!("Dayflower in Rust, with SQLite {sqlite}").into());
    window.run()?;
    Ok(())
}
