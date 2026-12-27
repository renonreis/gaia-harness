//! The option names come from the program, which lists them when it refuses an unknown one.
fn check<T: serde::de::DeserializeOwned>(file: &str, section: &str) {
    let load = |text: &str| toml::from_str::<T>(text).err().map(|e| e.to_string());
    assert_eq!(load(&section.split('`').filter(|c| c.contains(" = ")).collect::<Vec<_>>().join("\n")), None, "{file}");
    for table in ["", "limits."] {
        let refusal = load(&format!("{table}unknown = 1")).unwrap();
        let known = refusal.split_once("expected one of ").unwrap().1.split('`').skip(1).step_by(2);
        let missing = |o: &&str| *o != "limits" && !section.contains(&format!("`{table}{o} = "));
        assert_eq!(known.filter(missing).collect::<Vec<_>>(), [""; 0], "missing from {file} {table}");
    }
}

#[test]
fn every_option_is_in_its_section_with_an_example_that_loads() {
    let english = (include_str!("../docs/configuration.md"), include_str!("../README.md"), "](docs/configuration.md)");
    let portuguese = (
        include_str!("../docs/configuration.pt-BR.md"),
        include_str!("../README.pt-BR.md"),
        "](docs/configuration.pt-BR.md)",
    );
    for (page, readme, link) in [english, portuguese] {
        let (project, personal) = page.split_once("\n## `config.toml`").unwrap();
        check::<gaia::config::Project>("gaia.toml", project);
        check::<gaia::config::Personal>("config.toml", personal);
        assert!(readme.contains(link), "the README has to link to the page: {link}");
    }
}
