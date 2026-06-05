<!-- headroom:rtk-instructions -->
# RTK (Rust Token Killer) - Token-Optimized Commands

When running shell commands, **always prefix with `rtk`**. This reduces context
usage by 60-90% with zero behavior change. If rtk has no filter for a command,
it passes through unchanged — so it is always safe to use.

## Key Commands
```bash
# Git (59-80% savings)
rtk git status          rtk git diff            rtk git log

# Files & Search (60-75% savings)
rtk ls <path>           rtk read <file>         rtk grep <pattern>
rtk find <pattern>      rtk diff <file>

# Test (90-99% savings) — shows failures only
rtk pytest tests/       rtk cargo test          rtk test <cmd>

# Build & Lint (80-90% savings) — shows errors only
rtk tsc                 rtk lint                rtk cargo build
rtk prettier --check    rtk mypy                rtk ruff check

# Analysis (70-90% savings)
rtk err <cmd>           rtk log <file>          rtk json <file>
rtk summary <cmd>       rtk deps                rtk env

# GitHub (26-87% savings)
rtk gh pr view <n>      rtk gh run list         rtk gh issue list

# Infrastructure (85% savings)
rtk docker ps           rtk kubectl get         rtk docker logs <c>

# Package managers (70-90% savings)
rtk pip list            rtk pnpm install        rtk npm run <script>
```

## Rules
- In command chains, prefix each segment: `rtk git add . && rtk git commit -m "msg"`
- For debugging, use raw command without rtk prefix
- `rtk proxy <cmd>` runs command without filtering but tracks usage
<!-- /headroom:rtk-instructions -->


<claude-mem-context>
# Memory Context

# [rust-pet] recent context, 2026-06-06 1:33am GMT+9

Legend: 🎯session 🔴bugfix 🟣feature 🔄refactor ✅change 🔵discovery ⚖️decision 🚨security_alert 🔐security_note
Format: ID TIME TYPE TITLE
Fetch details: get_observations([IDs]) | Search: mem-search skill

Stats: 9 obs (3,260t read) | 50,304t work | 94% savings

### Jun 5, 2026
920 11:29p ⚖️ Rust Desktop Pet Project Initiated
921 " 🔵 rust-pet Project Directory State at Start
922 " 🔵 quickshell-desktop-pet Reference Project Located
923 " 🔵 RTK Token-Optimization Tool in Use
924 " 🔵 quickshell-desktop-pet Full Architecture Mapped
925 11:30p 🔵 Available Rust Crates for Desktop Pet Implementation
926 " 🔵 System Tray Crates Absent; Cairo Available for Rendering
927 " 🔵 gtk4-layer-shell 0.8.0 API Surface Confirmed
928 11:33p 🟣 rust-pet Initial Project Scaffold Created

Access 50k tokens of past work via get_observations([IDs]) or mem-search skill.
</claude-mem-context>