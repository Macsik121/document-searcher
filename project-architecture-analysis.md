# Технический аудит Document Searcher

**Репозиторий:** `C:\Users\максим\Documents\IT\projects\document-searcher`
**Дата:** 2026-11-16
**Статус сборки (Windows):** ✅ `cargo check --features windows-desktop` — успешно

---

## 1. Фактически реализованные возможности

### ✅ Выбор/открытие папки
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| GTK Portal (ashpd) | `src/src/app.rs` | 424–483 | ✅ Реализовано для Linux |
| Win32 SHBrowseForFolder | `src/src/app_win.rs` | 182–313 | ✅ Реализовано для Windows |
| zenity/kdialog/yad fallback | `src/src/app_win.rs` | 406–467 | ✅ Реализовано для Linux без GTK |
| Ручной ввод пути (UI) | `src/src/app_win.rs` | 1310–1334 | ✅ Реализовано |

### ✅ Рекурсивный поиск файлов
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| WalkDir-обход | `src/src/model/scanner.rs` | 73–122 | ✅ Реализовано |
| Фильтр по расширениям | `src/src/model/scanner.rs` | 19–28 | ✅ Реализовано |
| Пропуск скрытых папок | `src/src/model/scanner.rs` | 34–40 | ✅ Реализовано |
| Лимит размера 50 MiB | `src/src/model/scanner.rs` | 8, 101–104 | ✅ Реализовано |
| Отчёт о пропущенных файлах | `src/src/model/scanner.rs` | 12–17, 56–61 | ✅ Реализовано |

**Дата:** 2026-11-16
**Статус сборки (Windows):** ✅ `cargo check --features windows-desktop` — успешно

---

## 1. Фактически реализованные возможности
---

## 1. Фактически реализованные возможности

### ✅ Выбор/открытие папки
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| GTK Portal (ashpd) | `src/src/app.rs` | 424–483 | ✅ Реализовано для Linux |
| Win32 SHBrowseForFolder | `src/src/app_win.rs` | 182–313 | ✅ Реализовано для Windows |
| zenity/kdialog/yad fallback | `src/src/app_win.rs` | 406–467 | ✅ Реализовано для Linux без GTK |
| Ручной ввод пути (UI) | `src/src/app_win.rs` | 1310–1334 | ✅ Реализовано |

### ✅ Рекурсивный поиск файлов
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| WalkDir-обход | `src/src/model/scanner.rs` | 73–122 | ✅ Реализовано |
| Фильтр по расширениям | `src/src/model/scanner.rs` | 19–28 | ✅ Реализовано |
| Пропуск скрытых папок | `src/src/model/scanner.rs` | 34–40 | ✅ Реализовано |
| Лимит размера 50 MiB | `src/src/model/scanner.rs` | 8, 101–104 | ✅ Реализовано |
| Отчёт о пропущенных файлах | `src/src/model/scanner.rs` | 12–17, 56–61 | ✅ Реализовано |

**Поддерживаемые расширения** (`src/src/model/constants.rs:1–11`):
- Документы: `.docx`, `.pdf`
- Текст: `.txt`, `.md`, `.rs`, `.toml`, `.json`, `.xml`, `.html`, `.css`, `.js`, `.ts`
- Изображения (OCR): `.png`, `.jpg`, `.jpeg`, `.tiff`, `.bmp` — объявлены в `extractor.rs:21`, но не в`ALL_SUPPORTED_EXTENSIONS`

### ✅ Поиск подстроки
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| Case-insensitive поиск | `src/src/model/search.rs` | 63, 110–167 | ✅ Реализовано (через `char::to_lowercase`) |
| Контекст 20 символов | `src/src/model/search.rs` | 4, 149–154 | ✅ Реализовано |
| Потоковая выдача результатов | `src/src/model/search.rs` | 51–108 | ✅ Реализовано |
| Пагинация 100 результатов | `src/src/model/state.rs` | 90, 113–130 | ✅ Реализовано |

### ✅ Извлечение текста из DOCX
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| XML-парсинг quick-xml | `src/src/model/extractor.rs` | 581–628 | ✅ Реализовано |
| Обработка табов и переносов | `src/src/model/extractor.rs` | 606–620 | ✅ Реализовано |

### ✅ Извлечение текста из PDF
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| lopdf текстовый слой | `src/src/model/extractor.rs` | 1073–1096 | ✅ Реализовано |
| pdf-extract fallback | `src/src/model/extractor.rs` | 1098–1132 | ✅ Реализовано |
| ToUnicode CMap парсинг | `src/src/model/extractor.rs` | 754–832 | ✅ Реализовано |
| CP1251/Cyrillic декодирование | `src/src/model/extractor.rs` | 892–949 | ✅ Реализовано |
| afii/uniXXXX glyph names | `src/src/model/extractor.rs` | 634–701 | ✅ Реализовано |
| Postprocessing: нормализация пробелов | `src/src/model/extractor.rs` | 1038–1067 | ✅ Реализовано |

### ⚠️ OCR для изображений и отсканированных PDF
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| Tesseract CLI integration | `src/src/model/extractor.rs` | 1314–1369 | ✅ Реализовано (feature-gated) |
| pdftoppm для PDF→PNG | `src/src/model/extractor.rs` | 1419–1486 | ✅ Реализовано (feature-gated) |
| Windows WinRT OCR fallback | `src/src/model/extractor.rs` | 1153–1218 | ✅ Реализовано |
| Поиск бинарных путей tesseract/pdftoppm | `src/src/model/extractor.rs` | 1221–1311 | ✅ Реализовано |
| Языки OCR (eng+rus) | `src/src/model/extractor.rs` | 1355–1356 | ✅ Конфигурируется через env |

**Проблема:** OCR не включен по умолчанию — требует `--features ocr` или `--features windows-ocr`.

### ✅ Текстовые кодировки
| Компонент | Файл | Строки | Статус |
|-----------|------|--------|--------|
| UTF-8 / UTF-16 BOM detection | `src/src/model/extractor.rs` | 485–495 | ✅ Реализовано |
| chardetng + encoding_rs | `src/src/model/extractor.rs` | 507–532 | ✅ Реализовано |
| CP1251 (кириллица) | `src/src/model/extractor.rs` | 892–904 | ✅ Реализовано |

---

## 2. Платформенная поддержка

### ✅ Windows
- `app_win.rs` (2546 строк) — полноценный HTTP-сервер с embedded HTML/CSS/JS UI
- Win32 Shell API для диалогов папок
- WinRT OCR fallback
- Сборка: `cargo build --features windows-desktop`

### ⚠️ ALT Linux / Ubuntu (GTK)
- `app.rs` (738 строк) — GTK4/Libadwaita UI
- **Проблема:** `build.rs` пуст — gresource НЕ генерируется автоматически
- **Проблема:** Нет `generated-sources.json` — Flatpak-сборка невозможна без `cargo flatpak-generator`

### ✅ CLI (общий для всех платформ)
- `main.rs` — команды `scan`, `search`, `gui`
- Работает без UI-зависимостей

---

## 3. Архитектура и качество кода

### ✅ Сильные стороны
1. **Чистое разделение Model/ViewModel** — `model/` не зависит от GTK
2. **Асинхронный Worker** — `spawn_blocking` для CPU-тяжёлых операций
3. **Кэширование извлечённого текста** — LRU по (path, size, mtime) в `extractor.rs:26–45`
4. **Пагинация результатов** — не загружает всё в память
5. **Гибкий поиск расширений** — настраивается через env или API

### ⚠️ Проблемы

#### 3.1. build.rs не генерирует gresource
`src/build.rs:1–3` — пустой файл. Для GTK-сборки требуется:
```rust
fn main() {
    glib_build_tools::compile_resources(
        "data/resources",
        "data/resources/gresource.xml",
        "document-searcher.gresource",
    );
}
```
**Последствие:** `app.rs:726` ожидает `env!("DOCUMENT_SEARCHER_GRESOURCE")`, который не определён.

#### 3.2. Отсутствует generated-sources.json
Flatpak-манифест (`flatpak/org.gtk.DocumentSearcher.json:76`) требует этот файл для offline-сборки. Файлотсутствует.

#### 3.3. OCR — опциональный feature
По умолчанию `default = ["desktop-ui", "ocr"]`, но в Cargo.toml указан `ocr` без зависимостей от leptess.Реальная интеграция — через CLI tesseract/pdftoppm.

#### 3.4. Несоответствие ALL_SUPPORTED_EXTENSIONS
`constants.rs:2–4` перечисляет только текстовые форматы + docx + pdf. Изображения не включены, хотя extractor их поддерживает.

#### 3.5. Дублирование lopdf
Cargo.lock показывает две версии `lopdf` (0.31.0 и 0.34.0) — прямая зависимость + транзитивная через `pdf-extract`.

---

## 4. Тестируемость

### ✅ Unit-тесты есть
- `extractor.rs:1521–1795` — 14 тестов (PDF fixtures, CP1251, UTF-16, glyph names)
- `search.rs:169–298` — 8 тестов (case-insensitive, Unicode, streaming)
- `scanner.rs:125–184` — 4 теста (extensions, hidden files, size limit)
- `state.rs:139–183` — 3 теста (pagination, path change)
- `worker.rs:357–497` — 3 async-теста (scan/search flow)
- `app_win.rs:2459–2545` — 4 теста (JSON escape, indexed file whitelist)

### ⚠️ Проблемы
1. **Нет интеграционных тестов** — `tests/` пуст
2. **Нет тестов для GTK UI** — `app.rs` без тестов
3. **Нет тестов для OCR** — все OCR-тесты условно скомпилированы `#[cfg(not(any(feature = "ocr")))]`

---

## 5. Обработка ошибок

### ✅ Реализовано
- `anyhow::Result` везде в Model
- Graceful fallback: pdf-extract → lopdf → OCR
- Логирование через `tracing`
- Пропуск файлов с ошибками вместо паники

### ⚠️ Проблемы
1. **Windows path handling** — `normalize_platform_path` вызывается многократно, возможны race conditions
2. **Нет пользовательского отображения ошибок** в Windows UI — только в статус-баре

---

## 6. Производительность и отмена

### ✅ Реализовано
- `CancellationToken` для отмены поиска (`worker.rs:143, 153, 179–182`)
- `Semaphore` для ограничения параллелизма (`worker.rs:32, 44, 190–199`)
- Debounce 300ms для поискового запроса (`worker.rs:16, 154`)
- Generation counter для отбрасывания устаревших результатов (`worker.rs:30–31, 88, 179`)

### ⚠️ Проблемы
1. **Кэш не имеет TTL** — может расти бесконечно до `MAX_CACHE_ENTRIES` (4096)
2. **Нет отмены сканирования** — `cancel_scan()` только прерывает task, но WalkDir уже работает в `spawn_blocking`

---

## 7. Внешние зависимости OCR

### Требуемые бинарники (Linux):
- `tesseract` — `/usr/bin/tesseract`, `/usr/local/bin/tesseract`, `/app/bin/tesseract`
- `pdftoppm` — `/usr/bin/pdftoppm`, `/usr/local/bin/pdftoppm`, `/app/bin/pdftoppm`

### Требуемые бинарники (Windows):
- `tesseract.exe` — `C:\Program Files\Tesseract-OCR\`, `%LOCALAPPDATA%\Programs\Tesseract-OCR\`
- `pdftoppm.exe` — `C:\Program Files\poppler\bin\`, `%LOCALAPPDATA%\Programs\poppler\bin\`

### Flatpak:
- Leptonica 1.83.1, Tesseract 5.3.3, tessdata (eng) — включены в манифест

### WinRT OCR (Windows fallback):
- PowerShell + WinRT assemblies — работает без внешних бинарников

---

## 8. Сборка Flatpak

### ⚠️ Блокеры
1. **Нет generated-sources.json** — требуется выполнить:
    ```bash
    cargo install cargo-flatpak-generator
    cargo flatpak-generator --output flatpak/generated-sources.json
    ```

2. **gresource не компилируется** — требуется исправить `build.rs`

3. **Нет иконки** — `org.gtk.DocumentSearcher.png/svg` отсутствует

### ✅ Что готово
- Манифест `org.gtk.DocumentSearcher.json` — корректный
- desktop-файл, metainfo, gschema — на месте
- Модули leptonica, tesseract, tessdata — настроены

---

## 9. Пробелы относительно пользовательской цели

| Цель | Статус | Проблема |
|------|--------|----------|
| Выбрать папку | ✅ | — |
| Рекурсивно найти файлы | ✅ | — |
| Искать подстроку | ✅ | — |
| Извлекать текст из DOCX | ✅ | — |
| Извлекать текст из PDF | ✅ | — |
ует внешние бинарники |
| OCR для сканированных PDF | ⚠️ | Feature-gated, требует pdftoppm + tesseract |
| Windows | ✅ | Сборка работает, UI через embedded browser |
| ALT Linux | ⚠️ | gresource не генерируется, нет generated-sources.json |
| Ubuntu | ⚠️ | Аналогично ALT Linux |

---

## 10. Definition of Done (измеримый)

### Критерий 1: Сборка Linux GTK
- [ ] `build.rs` вызывает `glib_build_tools::compile_resources`
- [ ] `cargo build --features desktop` завершается без ошибок
- [ ] Запуск `target/release/document-searcher` открывает GTK-окно

### Критерий 2: Flatpak
- [ ] `generated-sources.json` существует и содержит все зависимости
- [ ] `flatpak-builder ... org.gtk.DocumentSearcher.json` завершается успешно
- [ ] `flatpak run org.gtk.DocumentSearcher` открывает окно

### Критерий 3: OCR
- [ ] `cargo build --features desktop` (ocr включён по умолчанию) компилируется
- [ ] Тест с PNG-изображением с текстом возвращает распознанный текст
- [ ] Тест со сканированным PDF возвращает текст

### Критерий 4: Поиск
- [ ] Тест: поиск "needle" в 100 файлах завершается < 5 секунд
- [ ] Тест: отмена поиска прекращает обработку в течение 1 секунды
- [ ] Тест: пагинация корректно показывает "Показать ещё"

### Критерий 5: Кодировки
- [ ] Тест: CP1251-файл корректно декодируется в кириллицу
- [ ] Тест: UTF-16LE BOM файл читается без артефактов
- [ ] Тест: смешанный PDF (кириллица + латиница) извлекается полностью

---

## Рекомендации по приоритетам

1. **P0 (блокер):** Исправить `build.rs` для компиляции gresource
2. **P0 (блокер):** Сгенерировать `generated-sources.json` для Flatpak
3. **P1:** Добавить иконку приложения
4. **P1:** Включить изображения в `ALL_SUPPORTED_EXTENSIONS`
5. **P2:** Унифицировать версии lopdf (использовать 0.34 везде)
6. **P2:** Добавить TTL для кэша извлечённого текста
7. **P3:** Добавить интеграционные тесты с реальными файлами
8. **P3:** Документировать установку tesseract/pdftoppm для Windows