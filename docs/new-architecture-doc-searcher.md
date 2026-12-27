# Новая архитектура

> Этот документ описывает новую архитектуру document-searcher, которая мне случайно пришла в голову, но которая в разы улучшит UX сотрудников компании на производстве, и сделает архитектуру намного сильнее и надёжнее.

## Общие мысли

> Здесь выделены именно те слова, которые делают архитектуру сильнее.

1. также включает в себя разделение на **GUI** и **CLI**, т.к. это удобно.
2. ограничиваем **глубину поиска** и **конкретные папки/подпапки** для поиска подстроки в документах на файловой системе.
3. используем **open-source решений** для того, чтобы производить **OCR** быстро.
4. делаем **распределённую обработку документов**, а не локальную на компьютере. **Свои сервера** - 7-10 старых телефонов.
5. обеспечиваем **безопасность** тех документов / фото, которые проходят через нашу систему.
6. Проводим **нагрузочное тестирование** распределённой обработки файлов. Оно должно нагружать систему в условиях, которые превышают обычные, чтобы обеспечить надёжность при работе в проде в компании.
7. Нужно обеспечить **развёртывание** на машинах компании / моих серверах, чтобы удобно поставлять это ПО.
8. Ведём инженерные документы: 8.1. Наша архитектура, как она есть **As-Is**. 8.2. Принятые / отвергнутые **архитектурные решения**. 8.3. Отчёты по **нагрузочным тестам** распределённой системы.

## Pipeline обработки запроса

> Здесь я описываю ориентировочный / опорный pipeline, который производится при инициализации поиска подстроки по файлам сотрудником компании, нажав **Enter / Search Icon**.

*My initial thoughts*: GUI (start progress bar) ---> POST https://our-awesome-hosting.ru/search&str=entered-string ---> Node.js server ---> Distributed docs / images handling - Core logic --- <Array<substring-findings-within-docs-result>> ---> Node.js server --- Response --> GUI ---> re-rendered content.

1. Общая, упрощённая схема.

```mermaid
flowchart LR
    GUI["GUI<br/>пользователь вводит строку<br/>старт progress bar"]
    POST["POST https://our-awesome-hosting.ru/search?str=entered-string"]
    NODE["Node.js server<br/>API / оркестрация"]
    RESP["HTTP Response<br/>JSON с результатами"]
    RENDER["GUI<br/>re-render результатов<br/>скрытие progress bar"]

    GUI --> POST --> NODE

    subgraph CORE["Distributed docs/images handling — Core logic"]
        direction TB
        CORE_IN["Приём задачи поиска"]
        Q["Очередь задач / Broker"]
        DISP["Dispatcher / Scheduler"]
        STORE["Хранилище файлов<br/>PDF / DOCX / images"]
        EXT["Text extraction<br/>native PDF / DOCX"]
        OCR["OCR workers<br/>Tesseract / PaddleOCR / Occular"]
        IDX["Index / Search<br/>SQLite FTS5 / OpenSearch"]
        AGG["Aggregator<br/>сбор вхождений"]
        CORE_OUT["Array&lt;substring-findings-within-docs-result&gt;"]

        CORE_IN --> Q --> DISP
        DISP --> EXT
        DISP --> OCR
        STORE --> EXT
        STORE --> OCR
        EXT --> IDX
        OCR --> IDX
        IDX --> AGG --> CORE_OUT
    end

    NODE --> CORE_IN
    CORE_OUT --> NODE
    NODE --> RESP --> GUI --> RENDER
```

2. Более архитектурно-robust схема

```mermaid
flowchart TB
    subgraph GUI_LAYER["GUI"]
        GUI["GUI<br/>ввод строки поиска"]
        PROG["Progress bar / статус задачи"]
        RENDER["Re-render результатов<br/>с сниппетами и подсветкой"]
    end

    subgraph API_LAYER["Node.js API"]
        POST["POST /search?str=..."]
        STATUS["GET /search/status/:jobId<br/>или WebSocket/SSE"]
        RESP["Response: jobId / результаты"]
    end

    subgraph QUERY["Query pipeline (быстрый путь)"]
        QS["Query service"]
        FTS["Full-text index<br/>SQLite FTS5 / OpenSearch"]
        AGG["Aggregator<br/>path, page, snippet, score"]
    end

    subgraph INGEST["Ingestion pipeline (фоновый)"]
        SCAN["Scanner / watcher<br/>рекурсивный обход, глубина"]
        HASH["Hash check<br/>дедупликация и изменения"]
        QUEUE["Queue / Broker<br/>retries, DLQ"]
        DISP["Dispatcher"]
        EXT["Native extraction<br/>PDF / DOCX"]
        OCR["OCR workers<br/>Tesseract / PaddleOCR / Occular"]
        INDEXER["Indexer"]
    end

    subgraph STORAGE["Хранилище и безопасность"]
        FILES["Encrypted file storage<br/>PDF / DOCX / images"]
        DB["Metadata DB<br/>PostgreSQL"]
        SEC["Air-gapped perimeter<br/>egress filtering, DLP, KMS"]
    end

    GUI --> POST --> QS
    QS --> FTS --> AGG --> RESP --> GUI
    GUI --> PROG
    PROG --> STATUS --> GUI

    SCAN --> HASH --> QUEUE --> DISP
    DISP --> EXT
    DISP --> OCR
    EXT --> INDEXER
    OCR --> INDEXER
    INDEXER --> FTS
    INDEXER --> DB
    FILES --> EXT
    FILES --> OCR
    DB --> AGG
    SEC -.-> INGEST
    SEC -.-> QUERY
```

1. GUI
- Предварительно стоит на компьютере, приложение развёрнуто.
- Начинается с того, как пользователь запускает программу, загружаются папки с файловой системы, начиная с корневой /home/<username> - Нужно посмотреть, какая она на Alt Linux.;
- Приложение должно давать открываться из любого пути, в котором мы располагаемся через файловый менеджер / проводник (типа nautilus);
- Пользователь настраивает то, какие подпапки искать, и какую глубину задать;
- Вписывает подстроку и нажимает поиск **Enter / Search Icon**.
- Последовательно выводит найденные вхождения в документах и выводит их на GUI. Не все пачкой, сразу. Так более наглядно видно, что система работает, а не просто стоит с бесконечным progress bar'ом, ждёт результата.

2. Node.js сервер
- Развёрнутый на хостинге лёгенький сервер;
- Нет обработка файлов;
- Только accept запросов и отправка задания на основные сервера на обработку;
- Отправляет сами файлы.

POST /search
class SearchDocsReq {
    substring: String;
    documents: ...; // how to store documents?
}
Входные данные: 
1. Подстрока поиска внутри документов
2. Сами документы

Документы могут занимать несколько Мегабайт - 5-8 Мб - или даже десятки - 10-30 Мб. Могут быть в большом количестве количестве, около ~100.
Нужно понять, как их эффективно передавать. Скорее всего, передавать и обрабатывать последовательно, и не все сразу. Также, сходится с п. в GUI про последовательную обработку.

Выходные данные:
class 
Array<>
