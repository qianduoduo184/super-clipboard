# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
### Changed
### Deprecated
### Removed
### Fixed
### Security

## [1.1.26] - 2026-12-25

### Changed
- Made liquid glass an optional theme and restored the opaque standard theme as the default.
- Scoped glass colors, shapes, shadows, motion and native blur to the selected glass theme.
- Showed glass controls only for that theme, retaining parameters across theme switches and failed saves.

## [1.1.25] - 2026-12-24

### Fixed
- Authorized native version reads and added a synchronized build version fallback for About and update checks.
- Honored application transparency and blur settings when Windows requests reduced transparency.
- Removed the opaque native background beneath the transparent WebView.

### Added
- MIT license declaration in project/package metadata, About, README and installer resources.
- Regressions for effective material styles, version IPC failure and native background painting.

## [1.1.22] - 2026-12-18

### Fixed
- Removed duplicate initial file queries, retained fresh results when switching workspaces, and scoped cancellation to its owning request.
- Read settings independently of queued clipboard work during file search initialization.
- Accepted complete injected Ctrl double taps while keeping Ctrl+C/V from triggering the gesture.
- Prevented multiple instances from competing for global shortcuts and surfaced actual shortcut registration failures in settings.

### Added
- Native second-launch regression, delayed-query UI recovery and workspace cache checks, and file query/shortcut diagnostics.

## [1.1.21] - 2026-12-18

### Fixed
- Prevented a main-thread deadlock while restoring the window after a failed image paste. Visibility events are emitted after the native WebView callback releases its window lock.

### Added
- Native regression covering ten window hide/show cycles and delivered visibility events, plus UI coverage for failed image paste recovery.
- Native lifecycle regression now runs in CI and release checks.

## [1.1.20] - 2026-12-17

### Added
- Current UI design-system analysis and a proposal to simplify navigation, content actions and settings.
- A focused design proposal for a shared clipboard and file-search layout, controls, list rows, details and action bar.

### Changed
- Updated release descriptions, README links and version history to distinguish design proposals from implemented features.
- The proposed interface redesign is not implemented in this release; the installer retains the existing application UI.

## [1.1.19] - 2026-12-17

### Changed
- Reduced preview memory and idle resource use. Implementation and native acceptance limits are documented in docs/performance-optimization-2026-12-17.md.

## [1.1.16] - 2026-12-15

### Added
- Independently implemented P0–P3 productivity features: tags, notes, structured/pinyin/fuzzy/regex search, sequential paste, HTML capture, Ctrl+1–9 and Shift+Enter.
- Windows offline OCR with language selection, independent pinned windows, content actions, internal/external editing, application exclusions and preview masking.
- Sensitive-field encryption, auto-lock and an isolated encrypted vault; metadata and wrapped keys in history backups.
- Registered skins, UI scale and launch positioning; on-demand encrypted LAN/WebDAV/MQTT text sync, read-only text migration and portable export.

### Changed
- Validate paste target identity, focus and released modifiers; configurable per-application chords and delays.
- Defer hidden-window history work, reclaim idle previews and SQLite caches, and retain the six earlier performance improvements.

### Validation and limits
- Scope and native acceptance limits are documented in `docs/productivity-p0-p3.md`. Images remain outside field encryption and network sync; live service/device acceptance is pending.

## [0.1.1] - 2026-06-16

### Added
- File list copy/paste support for Windows clipboard (CF_HDROP format)
- Dynamic height virtual scrolling for variable-height list items
- Image rows now display at 3x height (198px) with 120x120px thumbnails
- Friendly error messages for update check failures

### Changed
- Update check now silently fails on startup instead of showing error popups
- Hidden type and source columns in history list for cleaner UI
- Only timestamp is now shown in item metadata
- Manual update check shows user-friendly messages for common scenarios
- Build optimizations: frontend build time reduced by 76% (6.04s → 1.44s)

### Fixed
- Fixed "copy is not implemented for files items" error when copying file lists
- Fixed cargo build error with invalid `jobs=0` setting
- Improved update check UX to avoid technical error messages

### Performance
- Frontend build time: 6.04s → 1.44s (76% improvement)
- Expected Rust build time: 6-8min → 2-3min (50-60% improvement)
- Binary size reduced by ~40-50% through strip and LTO optimizations

## [0.1.0] - 2026-06-10

### Added
- Initial release
- Windows clipboard monitoring with text/HTML/image/file support
- SQLite storage with FTS5 full-text search
- Virtual scrolling for large history lists (tested with 10k items)
- Global shortcut (Ctrl+Shift+V) to open quick panel
- System tray integration
- Auto-start on Windows login
- Favorite and soft-delete support
- Settings page with theme switching
- Auto-update functionality
- Drag-and-drop reordering
- Configurable navigation filters
- ESC key to hide window

### Technical
- Built with Tauri 2.0 + React + TypeScript
- Rust backend with Windows-native clipboard APIs
- WAL mode SQLite for better concurrency
- Image thumbnails with BMP storage
- 33 frontend unit tests with 100% pass rate
- Rust tests covering storage and blob operations

---

## 版本号说明

- **MAJOR**: 不兼容的 API 改动
- **MINOR**: 向后兼容的功能新增
- **PATCH**: 向后兼容的问题修正

## 链接

[Unreleased]: https://github.com/qianduoduo184/super-clipboard/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/qianduoduo184/super-clipboard/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/qianduoduo184/super-clipboard/releases/tag/v0.1.0
