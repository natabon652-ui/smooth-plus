# Smooth Plus

Панель вместо панели задач Windows 11: островки из стекла, «Пуск», Alt+Tab, быстрые настройки, буфер обмена.

Это изменённая версия программы [Smooth](https://github.com/fursonek/smooth) 0.5.0, автор оригинала — fursonek.
Изменения вносятся с 26 декабря 2026 года.
Smooth Plus делается отдельно, с автором оригинала и с Microsoft не связана. Описание исходной программы:
[docs/README-smooth-0.5.0.md](docs/README-smooth-0.5.0.md). Что изменено: [CHANGELOG.md](CHANGELOG.md).

## Установить

Windows 11, x64.

1. Скачайте `SmoothPlus-Setup.exe` со страницы последнего выпуска (Releases) и запустите, не меняя имя файла.
2. Подтвердите установку. Права администратора для неё не нужны.

Файл без платной цифровой подписи, поэтому Windows может предупредить о неизвестном издателе. Контрольные суммы лежат рядом
в `SHA256SUMS.txt`, а файлы собирает сам GitHub из этих исходников.

## Обновления

Панель несколько раз в день спрашивает GitHub, нет ли новой версии, и показывает, что в ней нового. Ставится она только по
кнопке «Обновить». Скачанный файл сверяется с контрольной суммой, а если новая версия не запустится, вернётся прежняя.
Выключается в «Настройки» → «О программе».

## Собрать самому

Нужны Rust (MSVC) и Windows SDK.

```
cargo build --release --locked -p smooth-shell
```

## English

Smooth Plus is a changed version of [Smooth](https://github.com/fursonek/smooth) 0.5.0 by fursonek: a bar of glass islands in place
of the Windows 11 taskbar. Download `SmoothPlus-Setup.exe` from the latest release and keep its name. New versions are announced
by the bar and installed only when you say so. It is an independent project, not connected with the author of Smooth or Microsoft.
Changed since 26 December 2026.

## Лицензия

[GPL-3.0](LICENSE), как и у оригинала.
Части `motion`, `shapes` и `compose` — MIT или Apache-2.0, тоже как у оригинала.
