# Product

## Register

brand

## Users

Python developers and teams who already use pytest, and increasingly let coding agents
(Claude Code, Cursor, Codex) run their tests in an edit-test loop. They arrive from a
GitHub link, a post or a search, are skeptical of "faster pytest" claims (several Rust
runners exist and none has stuck), and skim the page next to their editor in a normal
daylight office setting.

## Product Purpose

The site introduces pytest-oxide (`pyox`), a drop-in pytest runner written in Rust, and
documents it. Success: within 30 seconds a visitor has copied the install command and
understood why this one is safe to try (it runs real pytest, `pyox verify` proves it on
their suite). The docs answer every flag and integration question without a trip to the
source.

## Brand Personality

Precise, calm, technical. Confident through evidence, not adjectives: real terminal
output, measured numbers with their methodology, honest limitations. The tone of a
well-written datasheet. Motion explains how the tool works (files packed onto workers,
an import graph lighting up); it never decorates.

References: Astral (uv, ruff) for showing real commands and numbers up front; Linear for
calm density and restraint.

## Anti-references

- Generic SaaS templates: purple gradients, icon-card grids, fake customer logos.
- The dark neon "AI" look: black with glowing green or violet, glass panels, particles.
- Benchmarks without methodology, or claims the tool can't back up.

## Design Principles

1. Show the real thing: actual command output and measured numbers, never mock data.
2. Trust before speed: lead with "it is pytest", then prove the speed.
3. One idea per viewport; the page scrolls like a short technical argument.
4. Motion explains a mechanism or it doesn't ship.
5. Copyable everywhere: every command on the page is one click from the clipboard.

## Accessibility & Inclusion

WCAG 2.2 AA: body text ≥ 4.5:1, focus visible on every control, full keyboard use.
Every animation has a `prefers-reduced-motion` alternative that shows the final state;
no content depends on an animation having run.
