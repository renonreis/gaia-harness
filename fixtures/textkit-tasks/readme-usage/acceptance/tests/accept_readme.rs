#[test]
fn the_readme_documents_every_command() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/README.md");
    let readme = std::fs::read_to_string(path).unwrap();
    assert!(readme.contains("## Usage"), "no `## Usage` section");
    for command in ["textkit wrap", "textkit slug", "textkit stats"] {
        assert!(readme.contains(command), "no example of `{command}`");
    }
}
