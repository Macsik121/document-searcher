# Expert System Prompts for Document Searcher Project

This directory contains system prompts for three specialized experts needed to implement the document-searcher application.

## Experts

### 1. ALT Linux Desktop Developer Expert
**File:** `alt-linux-desktop-developer-prompt.md`

**Focus:** Technical implementation in Rust/GTK4/Libadwaita/Relm4 stack

**Key Responsibilities:**
- GTK4 widget implementation and lifecycle
- Libadwaita components (AdwApplicationWindow, AdwNavigationPage, etc.)
- Relm4 Component and FactoryComponent patterns
- Blueprint (.blp) UI files
- Flatpak packaging and portals (ashpd)
- Async worker pattern with Tokio
- Text extraction (docx, pdf, OCR with tesseract)

**Use When:**
- Writing Rust code for UI components
- Implementing text extraction logic
- Debugging Flatpak build issues
- Setting up Portal file access

---

### 2. Software Architecture Expert
**File:** `software-architecture-expert-prompt.md`

**Focus:** Clean architecture, design patterns, module boundaries

**Key Responsibilities:**
- MVVM architecture enforcement
- Layer separation (Model/ViewModel/View/Worker)
- Design pattern selection (Strategy, Observer, Command)
- Dependency injection and testability
- Message flow design
- Code quality and smell detection

**Use When:**
- Designing module structure
- Refactoring existing code
- Reviewing architecture decisions
- Planning new features

---

### 3. UI Design Expert
**File:** `ui-design-expert-prompt.md`

**Focus:** Visual design, interaction patterns, accessibility

**Key Responsibilities:**
- GNOME Human Interface Guidelines compliance
- Layout specifications (50/50 split, responsive design)
- Color palette and typography
- Accessibility (WCAG 2.1 AA, keyboard navigation)
- Interaction states (loading, error, empty, success)
- CSS styling and microinteractions

**Use When:**
- Designing Blueprint layouts
- Choosing colors and spacing
- Implementing accessible UI
- Creating visual mockups

---

## How to Use These Prompts

### For LLM-based Agents
1. Copy the entire content of the desired expert's prompt file
2. Use it as the system message for the LLM
3. The LLM will adopt that expert's perspective and knowledge

### Example Usage with Claude
```
System: [Paste content of alt-linux-desktop-developer-prompt.md]

User: Implement the file scanning worker for document-searcher
```

### For Code Review Sessions
1. Load multiple experts in parallel
2. Each reviews the same code from their perspective
3. Consolidate feedback for comprehensive improvements

---

## Collaboration Pattern

For best results, use experts in sequence:

1. **Architecture Expert** → Define module structure, message flow
2. **UI Design Expert** → Specify visual layout, interactions
3. **Desktop Developer** → Implement based on architecture + design specs

Or use all three in parallel for comprehensive review of existing code.

---

## Project-Specific Context

All prompts are pre-loaded with:
- Document Searcher project structure
- MVVM + Relm4 architecture requirements
- UI layout specifications (vertical split, search/results panes)
- Functional requirements (scanning, extraction, search)
- ALT Linux / Flatpak specific considerations

The prompts reference actual project files:
- `src/model/state.rs`, `src/model/worker.rs`
- `src/widgets/sidebar.rs`, `src/widgets/results_list.rs`
- `data/resources/window.blp`
- `flatpak/org.gtk.DocumentSearcher.json`

---

## Updating Prompts

When project requirements change:
1. Update the relevant sections in the prompt files
2. Keep architecture decisions synchronized across all prompts
3. Version the prompts if significant changes occur

Last Updated: 2026-11-15
