# Add a text or a language

This guide adds a text to the pages of the site, or a whole language. The site is in French, English and Spanish.

## Add a text

1. Add the key to the struct `Messages` in `crates/ubac-web/src/i18n.rs`.

2. Add its text to the three catalogues: `crates/ubac-web/src/i18n/fr.rs`, `en.rs` and `es.rs`. A catalogue that
   lacks the key does not compile.

3. Use the text:

    - in a template of `web/`, write `{{ t.key }}`;
    - in a script, read it from the `data-messages` attribute of `<main>`. A script holds no sentence of its own.

4. If the text holds a value, write it as a `{placeholder}`, with the same name in the three languages. If the text
   depends on a number or a date, use the functions of `crates/ubac-web/src/format.rs`.

5. Run the tests:

    ```sh
    make test
    ```

    They refuse an empty text, placeholders that differ between two languages, markup in a text, and a text left in
    a template or a script of `web/`.

## Add a language

1. Add the language to `Lang` in `crates/ubac-core/src/lang.rs`: its code, its Open Graph locale, its plural rule
   and its number grouping.

2. Add its catalogue, `crates/ubac-web/src/i18n/<code>.rs`.

3. Add its country names, `data/countries-<code>.json`, from the Unicode CLDR: the `territories.json` of the
   language, kept to the codes of `data/pays.json`.

4. Build, and follow the compiler: each place that must know the new language fails until it does.

    ```sh
    make check
    ```

5. Run the tests:

    ```sh
    make test
    ```

6. If the language is not in `WINTER_LANGS` of `web/common.js`, the Winter basemap of its pages is the style without
   a language, `winter.json`. Load a map in the new language and switch the basemap to check it.

## Related

- [Routes](../reference/routes.md): the addresses of a page in each language.
- [Languages and addresses](../explanation/languages-and-addresses.md): why the texts are compiled in.
