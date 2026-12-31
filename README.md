# Auriga

Auriga is initialized as a Node.js project with an npm lockfile and pstack workflow foundations. No business feature is assumed yet.

## Runtime

- Node.js 22.20.x
- npm 10.9.x
- npm lockfile v3

## Setup

```bash
npx skills install
npm ci
```

## Checks

```bash
npm run format
npm run lint
npm run typecheck
npm run secret-scan
npm run deps:check
npm test
npm run build
```

Run the complete local gate with `npm run verify`.

## Workflow

Use an isolated branch or worktree for each requirement. Keep one requirement per pull request. Record requirements, design decisions, and verification evidence under `docs/`.

The pstack skills are restored into `.agents/skills` by `npx skills install`. The directory is generated locally and ignored, while `skills-lock.json` pins the installation. Start a new task with `poteto-mode` and use the narrower skills it selects for clarification, design, implementation, review, and verification.

