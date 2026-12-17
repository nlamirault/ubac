# Languages and addresses

The site is in French, English and Spanish. This page explains why the language is the first segment of the path,
why the rest of the path is in English, and why the texts are compiled into the binary.

## The language is in the path

A page in English is `/en/resort/gourette`, the same page in French `/fr/resort/gourette`. The language could have
been a cookie, a query string or the `Accept-Language` header alone. It is in the path because of what a path is: a
name that a link, a search engine and a cache all understand the same way.

- A link to a page is a link to that page in that language.
- A browser or a proxy keeps a page under its whole address, so two languages never share a cache entry.
- A search engine reads the alternates each page declares and indexes each language on its own.

Only one answer depends on `Accept-Language`: `/`, which redirects to the home page in the language the browser
asks for, and to French when none matches. It is the only answer with `Vary: Accept-Language`, and it is never
stored.

The redirect is temporary, because the next visitor may read another language. A visitor who wants another one uses
the language switch of the footer, which leads to the same page in that language, the same view of a country
included.

## The rest of the path is in English

After the language, the path is the same in every language: `/fr/country/fr/ground`, not `/fr/pays/fr/sol`. Resort
slugs and resort names are not translated either.

With one set of paths the router has one set of routes, switching the language is replacing one segment, and the
names of the measures (`fresh`, `ground`) are the same everywhere. Translated paths would need a set of routes per
language and a language switch that translates an address.

## The API has no language

`/api/stations`, `/api/forecast/{slug}` and `/api/domain/{slug}` answer the same thing to every visitor, so they
have no language prefix. The one exception is the Wikipedia summary, which is a text: its language is the last
segment of its path, `/api/summary/{slug}/{lang}`. The Worker stores one answer per address, so each language has
its own entry.

## The old addresses still work

Before the languages the site was in French only, with French paths: `/pays/fr`, `/station/gourette`. Those
addresses were public. Each one answers a permanent redirect to its address of today, in French for a page, so
existing links and search results keep working.

An old address that named nothing still answers `404`, and never a redirect to an address that would. The anchors
changed too, and an anchor cannot be redirected by a server: a link to `/#pays` reaches the page without its
section.

## The texts are in the binary

Each language is a Rust constant of the type `Messages`, whose fields are the keys. The catalogues are compiled into
the binary.

The first reason is the Worker: it reads no file and parses nothing at run time. The second is the compiler: a key that a language lacks does not compile, so a page can
never show a missing text. No translation library was added for this.

The compiler cannot see everything, so tests check the rest: no empty text, the same placeholders in the three
languages, no markup in a text, and no text left in a template or a script.

Numbers, dates and plurals are code, not text. French counts zero as singular, English and Spanish do not; French
writes `1 850`, English `1,850`, and Spanish `1850` but `12.345`. These rules live with the language
(`crates/ubac-core/src/lang.rs`) and in `crates/ubac-web/src/format.rs`.

## When Wikipedia has no article

A resort page shows the introduction of the Wikipedia article of its language. Many resorts have no article in
every language. The page then shows the article of the language of the country of the resort, then of the others,
sets the `lang` of that text and says so: "Text in French: Wikipedia has no article in English."

A Wikipedia that fails is not a missing article. Only "no article" leads to the next language, so a page never
shows another language because of a timeout: it says that the description is unavailable, in its own language.

## Related

- [Routes](../reference/routes.md)
- [Add a text or a language](../how-to/add-a-text-or-a-language.md)
