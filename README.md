# Smooth Plus

**Русский** · [English](#smooth-plus-in-english)

Панель вместо панели задач Windows 11: островки из стекла, «Пуск», Alt+Tab, быстрые настройки, буфер обмена.

Это изменённая версия программы [Smooth](https://github.com/fursonek/smooth) 0.5.0, автор оригинала — fursonek.
Изменения вносятся с 26 декабря 2026 года.
Smooth Plus делается отдельно, с автором оригинала и с Microsoft не связана. Описание исходной программы:
[docs/README-smooth-0.5.0.md](docs/README-smooth-0.5.0.md). Что изменено: [CHANGELOG.md](CHANGELOG.md).

![Вся панель на рабочем столе](docs/images/plus/desktop-ru.png)

![Пуск, главная панель и быстрые настройки](docs/images/plus/windows-ru.png)

## 🔥 Гиперкастомизация

Собери панель под себя. Почти всё меняется мышкой, и результат видно сразу.

- 🎨 **7 оформлений стекла:** Стандарт, Жидкое стекло, Серебро, Обсидиан, Северное сияние, Матовый и Хамелеон, который берёт цвета с твоих обоев.
- 🪟 **9 видов окна настроек:** Матовое стекло, Небо, Море, Точки, Круглый, Как Windows, Зелёный, Игровой и Простой, каждый тёмный и светлый.
- 💾 **Свои темы.** Настроил, назвал, сохранил, переключаешь одним щелчком.
- 🧭 **Любая сторона экрана:** сверху, снизу, слева, справа.
- 🖥️ **Каждый монитор живёт своей жизнью:** своё место, своя тема, свой размер.
- 🧩 **19 островков.** Двигай, прячь, меняй местами, закрепляй.
- 🎚️ **Ползунки на всё:** масштаб, расстояние, закругление, тень и её мягкость, скорость и упругость анимаций.
- ✨ **Единая форма значков** на панели, в «Пуске» и в окошках.
- ⚡ **Быстрые настройки из твоих кнопок:** выбери нужные и расставь как хочешь.

![Семь оформлений и светлая тема](docs/images/plus/themes-ru.png)

![Панель сверху, снизу, слева и справа](docs/images/plus/sides-ru.png)

![Окно выезжает из панели или открывается отдельно](docs/images/plus/open-ru.png)

![Окно настроек](docs/images/plus/settings-ru.png)

![Девять видов окна настроек](docs/images/plus/looks-ru.png)

## 🚀 Крутые фишки

- 🎧 **Discord прямо на панели.** Видно, сколько идёт звонок, микрофон и звук выключаются одним щелчком.
- 💬 **Отвечай на сообщения с островка,** не открывая программу, если она это разрешает.
- 💿 **Живая музыка.** Обложка крутится, как пластинка, а островок окрашивается в цвет альбома.
- 🔊 **Громкость каждой программы** колесом мыши по её значку.
- 🎮 **Панель поверх игры.** Подержал мышь у края, и она выехала.
- 🪟 **Одно сочетание клавиш, и всё на местах:** нужные программы открылись и встали, как ты настроил.
- ⏪ **Перезагрузил ПК, а окна вернулись** одной кнопкой.
- 🔍 **Найди скриншот по тексту на нём.** Работает без интернета.

![Звонок Discord, сообщение, ответ и счётчики на панели](docs/images/plus/features-ru.png)

![Заметки и буфер обмена](docs/images/plus/notes-clipboard-ru.png)

> Всё это добавлено к Smooth 0.5.0. Стекло, «Пуск» с поиском, живые окна в Alt+Tab и Win+V с картинками достались от оригинала.

## Установить

Windows 11, x64.

1. Скачайте `SmoothPlus-Setup.exe` со страницы последнего выпуска (Releases) и запустите, не меняя имя файла.
2. Подтвердите установку. Права администратора для неё не нужны.

Файл без платной цифровой подписи, поэтому Windows может предупредить о неизвестном издателе. Контрольные суммы лежат рядом
в `SHA256SUMS.txt`, а файлы собирает сам GitHub из этих исходников.

## Обновления

Панель несколько раз в день спрашивает GitHub, нет ли новой версии, и показывает, что в ней нового. Ставится она только по
кнопке «Обновить». Скачанный файл сверяется с контрольной суммой, а если новая версия не запустится, вернётся прежняя.
Выключается в «Настройки» → «Данные и о программе».

## Собрать самому

Нужны Rust (MSVC) и Windows SDK.

```
cargo build --release --locked -p smooth-shell
```

---

# Smooth Plus in English

A bar in place of the Windows 11 taskbar: islands of glass, Start, Alt+Tab, quick settings, clipboard.

This is a changed version of [Smooth](https://github.com/fursonek/smooth) 0.5.0; the author of the original is fursonek.
Changed since 26 December 2026. Smooth Plus is made separately and is not connected with the author of the original or with Microsoft.
About the original program: [docs/README-smooth-0.5.0.md](docs/README-smooth-0.5.0.md). What has changed: [CHANGELOG.md](CHANGELOG.md).

![The whole bar on the desktop](docs/images/plus/desktop-en.png)

![Start, the home panel and quick settings](docs/images/plus/windows-en.png)

## 🔥 Make it yours

Build the bar you want. Almost everything is done with the mouse, and you see the result at once.

- 🎨 **7 designs of the glass:** Standard, Liquid glass, Silver, Obsidian, Northern lights, Matte, and Chameleon, which takes its colours from your wallpaper.
- 🪟 **9 looks for the settings window:** Frosted, Sky, Sea, Dots, Round, Windows, Green, Console and Plain, each of them dark and light.
- 💾 **Themes of your own.** Set it up, name it, save it, switch with one click.
- 🧭 **Any side of the screen:** top, bottom, left, right.
- 🖥️ **Each monitor has a life of its own:** its own place, theme and size.
- 🧩 **19 islands.** Move them, hide them, swap them, lock them.
- 🎚️ **Sliders for everything:** scale, gaps, corners, the shadow and its softness, the speed and bounce of animations.
- ✨ **One shape for all icons** on the bar, in Start and in the panels.
- ⚡ **Quick settings made of your buttons:** pick the ones you need and arrange them as you like.

![Seven designs and the light theme](docs/images/plus/themes-en.png)

![The bar at the top, bottom, left and right](docs/images/plus/sides-en.png)

![A window slides out of the bar or opens separately](docs/images/plus/open-en.png)

![The settings](docs/images/plus/settings-en.png)

![Nine looks of the settings window](docs/images/plus/looks-en.png)

## 🚀 Cool things

- 🎧 **Discord right on the bar.** See how long the call lasts, and turn the microphone and sound off with one click.
- 💬 **Reply to messages on the island** without opening the program, if it allows that.
- 💿 **Living music.** The cover turns like a record, and the island takes the colour of the album.
- 🔊 **The volume of each app** with the mouse wheel over its icon.
- 🎮 **The bar over a game.** Hold the pointer at the edge, and it slides out.
- 🪟 **One shortcut, everything in place:** the programs you need open and stand where you put them.
- ⏪ **Restart the PC and bring your windows back** with one button.
- 🔍 **Find a screenshot by the text on it.** Works without the internet.

![A Discord call, a message, a reply and badges on the bar](docs/images/plus/features-en.png)

![Notes and the clipboard](docs/images/plus/notes-clipboard-en.png)

> All of this was added to Smooth 0.5.0. The glass, Start with search, live windows in Alt+Tab and Win+V with pictures come from the original.

## Install

Windows 11, x64.

1. Download `SmoothPlus-Setup.exe` from the page of the latest release (Releases) and run it without changing its name.
2. Confirm the installation. It needs no administrator rights.

The file has no paid digital signature, so Windows may warn about an unknown publisher. The checksums are next to it in
`SHA256SUMS.txt`, and GitHub itself builds the files from this source.

## Updates

A few times a day the bar asks GitHub whether there is a new version, and shows what is new in it. It is installed only when you
press "Update now". The downloaded file is compared with its checksum, and if the new version does not start, the one before comes back.
You can turn this off in Settings → Data and about.

## Build it yourself

You need Rust (MSVC) and the Windows SDK.

```
cargo build --release --locked -p smooth-shell
```

## Лицензия / Licence

[GPL-3.0](LICENSE), как и у оригинала.
Части `motion`, `shapes` и `compose` — MIT или Apache-2.0, тоже как у оригинала.

[GPL-3.0](LICENSE), like the original. The parts `motion`, `shapes` and `compose` are MIT or Apache-2.0, also like the original.
