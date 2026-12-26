//! Print the HTML GitLab renders for the Markdown on the standard input, for
//! `scripts/render_sweep.py`.

use std::io::{Read, Write};

use markmot::Renderer;

fn main() {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .expect("the standard input is UTF-8");
    std::io::stdout()
        .write_all(Renderer::GitLab.html(&text).as_bytes())
        .expect("the standard output is writable");
}
