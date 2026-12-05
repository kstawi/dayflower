// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

fn main() {
    // Debug builds (and so the tests) keep element debug info, which the tests need to find elements; release
    // builds leave it out.
    let debug = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    // A .slint error fails the build here, with the compiler's message.
    slint_build::compile_with_config("ui/app.slint", config).expect("the Slint UI compiles");
}
