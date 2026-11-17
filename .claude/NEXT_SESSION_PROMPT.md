# Next Session Prompt: Document Searcher Project Continuation

## Project Overview

You are continuing development of **Document Searcher** — a desktop application for ALT Linux that searches text inside documents (PDF, DOCX, TXT, images via OCR).

**Repository:** `C:\Users\максим\Documents\IT\projects\document-searcher`

### Tech Stack
- **Language:** Rust (2021 edition)
- **UI Framework:** GTK4 0.8 + Libadwaita 0.6 + Relm4 0.8
- **UI Definition:** Blueprint (.blp files)
- **Architecture:** MVVM with async workers
- **Packaging:** Flatpak for ALT Linux
- **Document Processing:** lopdf, pdf-extract, quick-xml (docx), leptess (OCR)

### Current Status
- Basic project structure exists
- Cargo.toml configured with features: `desktop`, `ocr`, `windows-desktop`
- Some code written but **incomplete** — check recent commits for progress

---

## Your Mission

Continue development toward a working application. The end goal is:

1. **Folder Scanning:** Recursive scan with file filtering by extension
2. **Text Extraction:** Support .txt, .docx, .pdf, and OCR for images
3. **Search:** Case-insensitive substring search with context (20 chars before/after)
4. **UI:** Two-pane layout (files list | search + results)
5. **Flatpak:** Buildable Flatpak package with Portal file access

---

## Available Expert Agents

You have three specialized expert prompts available for delegation. Use them for complex tasks in their domains.

### Location of Expert Prompts
```
.claude/expert-prompts/
├── alt-linux-desktop-developer-prompt.md    # GTK4/Relm4/Flatpak implementation
├── software-architecture-expert-prompt.md   # Architecture, patterns, refactoring
└── ui-design-expert-prompt.md               # Visual design, accessibility, GNOME HIG
```

### When to Use Each Expert

| Expert | Use For | Agent Type |
|--------|---------|------------|
| **alt-linux-desktop-developer** | Writing Rust/GTK4 code, Blueprint files, Flatpak manifests, async workers, text extraction logic | Any agent (spawn with this prompt as system context) |
| **software-architecture-expert** | Designing module structure, reviewing architecture, refactoring code smells, planning new features | `Plan` agent or spawn new agent |
| **ui-design-expert** | Layout specifications, CSS styling, accessibility compliance, GNOME HIG adherence | `Plan` agent or spawn new agent |

### How to Invoke Experts

**Option 1: Spawn Agent with Expert Prompt**
```
1. Read the expert prompt file: .claude/expert-prompts/alt-linux-desktop-developer-prompt.md
2. Spawn agent with Agent tool, passing the prompt content as part of the instructions
3. Agent will work with that expertise and return results
```

**Option 2: Use as Reference While Working**
```
Read the relevant expert prompt and apply its guidance directly while implementing
```

**Option 3: Parallel Review**
```
Spawn multiple agents with different expert prompts to review the same code from different perspectives
```

---

## Where to Start

### Step 1: Assess Current State
Run these commands to understand where the project stands:

```bash
# Check recent work
git log --oneline -10

# Review project structure
ls -la src/
ls -la data/resources/ 2>/dev/null || echo "data/resources not found"

# Check what compiles
cd src && cargo check --features desktop 2>&1 | head -50
```

### Step 2: Read Key Files
- `src/Cargo.toml` — dependencies and features
- `.claude/document-searcher-code.txt` — detailed implementation plan (if exists)
- `src/document-searcher-implementation-plan.txt` — another plan reference
- Recent source files in `src/src/` directory

### Step 3: Identify Next Task
Based on what's missing:
- **If UI not working:** Focus on Blueprint files and Relm4 components
- **If extraction not working:** Focus on extractor.rs and worker.rs
- **If search not working:** Focus on search logic and result display
- **If build fails:** Focus on dependencies and Flatpak setup

---

## Recommended Workflow

### For Implementation Tasks
1. **Read** the relevant expert prompt first
2. **Spawn agent** with `alt-linux-desktop-developer` expertise for code writing
3. **Verify** with `cargo build` and test

### For Architecture Decisions
1. **Spawn agent** with `software-architecture-expert` for analysis
2. **Get recommendations** on module structure, patterns
3. **Implement** using the architecture guidance

### For UI/UX Questions
1. **Spawn agent** with `ui-design-expert` for layout/accessibility review
2. **Get specifications** in Blueprint format with CSS
3. **Implement** the design

---

## Important Files to Check

### Source Code
```
src/src/
├── main.rs           # Entry point
├── app.rs            # Main Relm4 component
├── model/
│   ├── state.rs      # Data structures
│   ├── msg.rs        # Messages
│   ├── worker.rs     # Async processing
│   └── extractor.rs  # Text extraction
├── widgets/
│   ├── sidebar.rs    # Left pane
│   ├── search_bar.rs # Search input
│   └── results_list.rs # Results display
└── utils.rs          # Portal helpers
```

### UI Resources
```
src/data/resources/
├── window.blp        # Main UI definition
└── *.gschema.xml     # GSettings
```

### Flatpak
```
src/flatpak/
└── org.gtk.DocumentSearcher.json  # Manifest
```

---

## Constraints & Requirements

### Must Follow
- **MVVM Architecture:** Model (pure Rust) → ViewModel (Relm4 Component) → View (Blueprint)
- **Async Pattern:** CPU-heavy work in tokio workers, not UI thread
- **Portal Compliance:** Use ashpd for file access, no `--filesystem=host`
- **Offline Flatpak:** All deps in generated-sources.json

### Must Support
- **File Types:** .txt, .md, .pdf, .docx, .rtf, .odt, images (PNG, JPG for OCR)
- **Text Encodings:** UTF-8, CP1251 (Cyrillic), UTF-16
- **Search:** Case-insensitive, context preview (20 chars)
- **Pagination:** 100 results at a time with "Show more"

### Must Be
- **Accessible:** Keyboard navigation, screen reader support
- **Responsive:** Work at 800x600 minimum, scale to 1920x1080+
- **Native:** Follow GNOME HIG, use Adwaita styling

---

## Known Issues (Check if Still Relevant)

Based on git history:
- `a8128b6` mentions "Incomplete environment" — check NEXT_SESSION_PROMPT.md at repo root
- Previous commits mention "almost working search through .docx and .pdf"
- Cross-platform code for Windows / ALT Linux / Ubuntu attempted

---

## Quick Reference Commands

```bash
# Build for desktop (Linux)
cd src && cargo build --features desktop

# Build for Windows testing
cargo build --features windows-desktop

# Run tests
cargo test

# Generate Flatpak sources
cargo install cargo-flatpak-generator
cargo flatpak-generator --output flatpak/generated-sources.json

# Build Flatpak
flatpak-builder --force-clean --install-deps-from=flathub --user flatpak/build-dir flatpak/org.gtk.DocumentSearcher.json
```

---

## Final Instruction

**Start by assessing the current state, then proceed with implementation. Use expert agents for complex tasks. Focus on getting a minimal working version first, then iterate.**

When spawning agents, pass the expert prompt content as context so they have the full project knowledge.
