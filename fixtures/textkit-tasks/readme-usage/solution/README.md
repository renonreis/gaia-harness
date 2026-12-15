# textkit

Small text utilities with no dependencies: word wrap, slugs and counts.
Available as a library and as a `textkit` command that reads standard input.

## Usage

Wrap text at a width, breaking between words:

```sh
$ echo "aaa bbb ccc" | textkit wrap 7
aaa bbb
ccc
```

Turn text into a URL slug:

```sh
$ echo "Hello, World!" | textkit slug
hello-world
```

Count lines, words and characters:

```sh
$ printf "one two\nthree" | textkit stats
2 3 13
```
