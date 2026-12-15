use std::io::Read;

use textkit::slug::slugify;
use textkit::stats::stats;
use textkit::wrap::wrap;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    match args.first().map(String::as_str) {
        Some("wrap") => {
            let width: usize = args[1].parse().unwrap();
            for line in wrap(&input, width) {
                println!("{line}");
            }
        }
        Some("slug") => println!("{}", slugify(input.trim())),
        Some("stats") => {
            let counts = stats(&input);
            if args.get(1).map(String::as_str) == Some("--json") {
                println!(
                    "{{\"lines\":{},\"words\":{},\"chars\":{}}}",
                    counts.lines, counts.words, counts.chars
                );
            } else {
                println!("{} {} {}", counts.lines, counts.words, counts.chars);
            }
        }
        _ => println!("usage: textkit <wrap WIDTH|slug|stats>"),
    }
}
