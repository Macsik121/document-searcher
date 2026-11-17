# Аналитический отчёт по документам проекта Document Searcher

## 1. Заявленные цели и пользовательские сценарии

### Основная цель
Настольное приложение для поиска текста внутри локальных документов (PDF, DOCX, TXT, изображения через OCR). Проект развивается в двух вариантах:
- **Core/CLI** — консольный интерфейс, кроссплатформенный (Windows, ALT Linux, Ubuntu)
- **Desktop/GUI** — графический интерфейс для ALT Linux (Flatpak) и Windows (HTTP-сервер + браузер)

### Пользовательские сценарии (из SRS и README)

**UC-1: Выбор папки и сканирование**
- Пользователь запускает приложение с каталогом по умолчанию `/home/documents` (Linux) или через аргумент CLI
- Можно сменить папку через системный диалог (portal на Linux, folder picker на Windows)
- Рекурсивное сканирование с фильтрацией по расширениям, пропуск скрытых файлов, symlinks и файлов >50 MiB

**UC-2: Поиск подстроки**
- Ввод поискового запроса в GUI или CLI
- Debounce 300 мс в GUI для защиты от «keystroke bomb»
- Регистронезависимый Unicode-поиск
- Результаты с контекстом ±20 символов вокруг совпадения
- Пагинация по 100 результатов с кнопкой «Show more»

**UC-3: Открытие документа**
- Клик по файлу в списке результатов открывает его в приложении по умолчанию
- На Linux через `gio::AppInfo::launch_default_for_uri` и portal
- На Windows через `ShellExecuteW`

**UC-4: Повторный поиск по проиндексированной папке**
- Текст кэшируется в памяти (TEXT_CACHE)
- Повторные запросы выполняются мгновенно без повторного чтения диска

---

## 2. Поддерживаемые форматы и OCR/платформенные требования

### Поддерживаемые форматы (из SRS FR-2.1)

| Категория | Расширения | Метод извлечения |
|-----------|------------|------------------|
| Текстовые | `.txt`, `.md`, `.rs`, `.toml`, `.json`, `.xml`, `.html`, `.css`, `.js`, `.ts` | `std::fs::read_to_string` |
| Офисные | `.docx` | `docx-rs` / quick-xml из ZIP |
| PDF | `.pdf` | 3-уровневый пайплайн: lopdf → pdf-extract → OCR fallback |
| Изображения | `.png`, `.jpg`, `.jpeg`, `.tiff`, `.bmp` | Tesseract OCR |

### OCR и платформенные требования

**На ALT Linux (desktop feature):**
- GTK4 + Libadwaita + GLib development tools
- `tesseract` + `leptonica` + `poppler-tools` (pdftoppm)
- `zenity`/`kdialog`/`yad` для диалогов
- `xdg-utils` для открытия файлов
- tessdata: по умолчанию `eng+rus`, но Flatpak manifest содержит только `eng`

**На Windows (windows-desktop feature):**
- Чистый Rust, без C/C++ зависимостей
- Windows WinRT OCR как fallback при отсутствии внешних tesseract/pdftoppm
- HTTP-сервер + браузер в режиме `--app`

**На ALT Linux через Flatpak:**
- `org.freedesktop.Platform` 23.08
- Portal для доступа к файловой системе (`--talk-name=org.freedesktop.portal.Desktop`)
- Tesseract, Leptonica, tessdata собираются из source внутри Flatpak

---

## 3. Противоречия между документами

### 3.1 Расхождение OCR-языков
- **`extractor.rs`**: по умолчанию `eng+rus`
- **Flatpak manifest**: устанавливает `DOCUMENT_SEARCHER_OCR_LANG=eng` и поставляет только `eng.traineddata`
- **Статус**: известное расхождение, задокументировано как «не менять без проверки в ALT Linux VM»

### 3.2 Два параллельных GUI-подхода
- **`src/document-searcher-implementation-plan.txt`**: описывает Blueprint (.blp) + Relm4 factories
- **Фактическая реализация**: процедурный UI в `app.rs` (GTK4/Libadwaita) для desktop feature; HTTP+браузер в `app_win.rs` для windows-desktop feature
- **`docs/old-docs-during-the-work/document-searcher-implementation-plan.md`**: явно помечен как устаревший
- **Статус**: Blueprint устарел, но старый план не удалён из `src/`

### 3.3 Поддерживаемые расширения: разные списки
- **SRS FR-2.1**: txt, md, rs, toml, json, xml, html, css, js, ts, pdf, docx, png, jpg, jpeg, tiff, bmp
- **`src/document-searcher-implementation-plan.txt`**: txt, docx, pdf, md, rtf, odt
- **README**: фокус на `.docx` и `.pdf` по умолчанию, расширяемый через `--ext`
- **`last-implementation-plan.md`**: требует «единый контракт расширений» между scanner, extractor и UI
- **Статус**: рассинхронизация между `scanner.rs::ALL_SUPPORTED_EXTENSIONS` и `extractor.rs::TEXT_EXTENSIONS`

### 3.4 Форматы RTF/ODT
- **Старый план**: упоминает RTF, ODT
- **SRS**: не содержит RTF, ODT
- **Текущая реализация**: неясно без анализа кода

### 3.5 Идентификатор приложения
- **Новый**: `org.gtk.DocumentSearcher`
- **Старые файлы**: в путях встречаются остатки других имён
- **Статус**: частично унифицировано, но старый план в `src/document-searcher-implementation-plan.txt` не обновлён

### 3.6 Потоковый вывод в CLI
- **Требование из `last-implementation-plan.md`**: CLI должен выводить результаты по мере нахождения (streaming API)
- **Текущее поведение**: CLI получает весь `Vec<SearchMatch>` после завершения поиска
- **Статус**:gap между планом и реализацией

### 3.7 Открытие PDF с номером страницы
- **`last-implementation-plan.md`**: требует обработки `file:///...#page=N` с fallback
- **Известная ошибка**: `ShellExecuteW code 2` при передаче page URI
- **Статус**: требует исправления

---

## 4. Что должно войти в Definition of Done

### Core/CLI (проверяется на Windows и Linux)
- [ ] `cargo fmt --check` без ошибок
- [ ] `cargo clippy --lib --tests --no-default-features -- -D warnings` без предупреждений
- [ ] `cargo test --lib --no-default-features` — все тесты проходят
- [ ] CLI `scan <dir>` корректно выводит список файлов и счётчики пропусков
- [ ] CLI `search <dir> <query>` находит совпадения с контекстом ±20 символов
- [ ] Unicode-поиск работает корректно (кириллица, UTF-8 boundaries)
- [ ] Empty query не запускает extraction
- [ ] Scanner пропускает hidden files, symlinks, файлы >50 MiB

### Desktop GUI (проверяется только на ALT Linux VM)
- [ ] `cargo build --release --features desktop` успешно компилируется
- [ ] Окно запускается, CSS загружается из embedded GResource
- [ ] Начальный каталог `/home/documents` (или из GSettings)
- [ ] Portal folder chooser работает (выбор, отмена, доступ)
- [ ] GSettings сохраняет и восстанавливает `scan-path`
- [ ] Debounce 300 мс работает, rapid typing не блокирует UI
- [ ] Cancellation: новый запрос отменяет старый
- [ ] Результаты отображаются с подсветкой совпадений
- [ ] Пагинация по 100 результатов работает
- [ ] Открытие файла через GIO/portal работает
- [ ] OCR изображений и scanned PDF работает

### Windows GUI (windows-desktop feature)
- [ ] `cargo build --release --features windows-desktop` компилируется
- [ ] HTTP-сервер запускается, браузер открывается в `--app` режиме
- [ ] Диалог выбора папки работает
- [ ] Поиск и отображение результатов работают
- [ ] WinRT OCR fallback работает при отсутствии внешних tesseract/pdftoppm
- [ ] Открытие файлов через `ShellExecuteW` работает (без page URI)

### Flatpak (проверяется только на ALT Linux VM)
- [ ] `cargo flatpak-generator` создаёт `generated-sources.json`
- [ ] `flatpak-builder` успешно собирает пакет
- [ ] `flatpak run org.gtk.DocumentSearcher` запускается
- [ ] Portal permissions работают
- [ ] Schema discovery работает внутри sandbox
- [ ] OCR работает с tessdata из Flatpak

---

## 5. Критерии приёмки, которые можно проверить

### Автоматические проверки (CI/локально)
1. **Форматирование**: `cargo fmt --check` — exit code 0
2. **Статический анализ**: `cargo clippy -- -D warnings` — exit code 0
3. **Unit-тесты**: `cargo test --lib --no-default-features` — все тесты проходят
4. **Тесты ядра**: scanner, extractor (без OCR), search, worker — проходят

### Ручные проверки Core/CLI
1. Создать тестовый каталог с `.docx`, `.pdf`, `.txt`, hidden file, symlink, файлом >50 MiB
2. `document-searcher scan <dir>` — проверить что hidden/symlink/oversized пропущены
3. `document-searcher search <dir> "test"` — проверить вывод совпадений с контекстом
4. Проверить Unicode: поиск кириллицы, emojis
5. Проверить empty query: `search <dir> ""` — должен вернуть пустой результат без ошибок

### Ручные проверки Desktop GUI (требует ALT Linux VM)
1. Запуск приложения, проверка CSS-стилей
2. Смена папки через portal, отмена выбора, повторный выбор
3. Перезапуск приложения — проверка восстановления пути из GSettings
4. Быстрый ввод в search entry — проверка debounce и cancellation
5. Прокрутка результатов, кнопка «Show more»
6. Клик по файлу — открытие в приложении по умолчанию
7. OCR изображения/сканированного PDF

### Ручные проверки Windows GUI
1. Запуск `document-searcher .` из папки с документами
2. Диалог выбора папки (кнопка и текстовое поле)
3. Поиск, результаты, открытие файла
4. OCR при наличии/отсутствии внешних tesseract/pdftoppm

### Ручные проверки Flatpak
1. Сборка `flatpak-builder`
2. Установка и запуск `flatpak run org.gtk.DocumentSearcher`
3. Portal-диалоги внутри sandbox
4. OCR с tessdata из Flatpak (проверить язык)

---

## Примечания

1. **Рабочее дерево грязное** — это нормальное состояние, работа в процессе.
2. **Документы частично устарели** — `src/document-searcher-implementation-plan.txt` и старый план в `docs/old-docs-during-the-work/document-searcher-implementation-plan.md` описывают устаревший Blueprint-подход.
3. **Актуальная архитектура** описана в `docs/old-docs-during-the-work/architecture/` и `README.md`.
4. **Core проверен на Windows** (18 тестов прошли), но desktop/GUI/OCR/Flatpak требуют ALT Linux VM.
5. **Известные gaps**: рассинхронизация расширений, OCR language mismatch, streaming CLI, page URI fallback.