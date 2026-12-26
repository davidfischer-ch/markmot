//! The table of `docs/check.md`, which says of each check what the program does.

use std::fs;
use std::path::Path;

use markmot::CHECKS;

#[test]
fn the_documentation_lists_every_check_as_the_program_does() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/check.md");
    let page = fs::read_to_string(page).unwrap();
    // The table of the checks is the first one of the page.
    let rows: Vec<Vec<&str>> = page
        .lines()
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .filter(|line| line.starts_with("| `"))
        .map(|line| line.trim_matches('|').split('|').map(str::trim).collect())
        .collect();
    let expected: Vec<Vec<String>> = CHECKS
        .iter()
        .map(|check| {
            vec![
                format!("`{}`", check.name),
                check.code.unwrap_or("").to_owned(),
                check.by_default.as_str().to_owned(),
                check
                    .summary
                    .replace('#', "`#`")
                    .replace("** or __", "`**` or `__`"),
            ]
        })
        .collect();
    assert_eq!(rows, expected);
}
