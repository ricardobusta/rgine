# Bundled UI fonts

`NotoSans-Regular.ttf` is an unmodified static Noto Sans font for Latin,
Greek and Cyrillic text, from the Noto project. It is licensed under SIL Open
Font License 1.1 in [OFL.txt](OFL.txt).

Source: `https://github.com/notofonts/notofonts.github.io/blob/main/fonts/NotoSans/hinted/ttf/NotoSans-Regular.ttf`

SHA-256: `478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823`

Copyright 2022 The Noto Project Authors

`NotoSansSymbols-Subset.ttf` has 43 arrows, shapes and interface symbols that
the font above lacks. It is a merged subset of Noto Sans Symbols 2.003 and
Noto Sans Symbols 2 2.008 under the same license, taken from the
`@fontsource/noto-sans-symbols` and `@fontsource/noto-sans-symbols-2` 5.3.1
packages. Only native players contain it.

Source: `https://github.com/notofonts/symbols`

SHA-256: `a6b9c9a7e3ebb1dd73365665d12e564d03fda3bcae32fc8f77bb2e121776ca6e`

`NotoSansArabic-Regular.ttf` is an unmodified static Noto Sans Arabic font. An
exported native game contains it only when one of its texts has Arabic letters,
and then whole, because the rules that join the letters need every form.

Source: `https://github.com/notofonts/notofonts.github.io/blob/main/fonts/NotoSansArabic/unhinted/ttf/NotoSansArabic-Regular.ttf`

SHA-256: `bd86ca02f087d7f3c3788ba458fb6b73744c7639ed276b8d870dba6def6c40d0`

Copyright 2022 The Noto Project Authors

`NotoSansJP-Regular.otf` is the unmodified Japanese font of Noto Sans CJK
2.004. An exported native game contains only the characters that its texts use.

Source: `https://github.com/notofonts/noto-cjk/blob/main/Sans/SubsetOTF/JP/NotoSansJP-Regular.otf`

SHA-256: `dff723ba59d57d136764a04b9b2d03205544f7cd785a711442d6d2d085ac5073`

Copyright 2014-2021 Adobe (http://www.adobe.com/)

All of these have the license in [OFL.txt](OFL.txt). Web exports contain none
of them, because browsers have their own fonts. The command line tool contains
the last two and copies them into exports. Other scripts need a font of the
project in `[localization] fonts`.
