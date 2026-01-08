# Project Technology Stack Summary

## Frontend
- **Framework**: Svelte 5
- **Language**: TypeScript
- **Styling**: Tailwind CSS with DaisyUI
- **Icons**: Remixicon
- **Build Tools**: Vite, SvelteKit
- **Adapter**: @sveltejs/adapter-static

## Desktop Application
- **Framework**: Tauri 2
- **Language**: Rust (edition 2024)

## Dependencies

### JavaScript/TypeScript Dependencies
- @tauri-apps/api: ^2
- @tauri-apps/plugin-opener: ^2
- @tauri-apps/plugin-store: ~2
- remixicon: ^4.7.0
- svelte-sonner: ^1.0.7

### Development Dependencies
- @sveltejs/kit: ^2.9.0
- @sveltejs/vite-plugin-svelte: ^5.0.0
- @tailwindcss/vite: ^4.1.18
- @tauri-apps/cli: ^2
- autoprefixer: ^10.4.22
- daisyui: ^5.5.13
- postcss: ^8.5.6
- svelte: ^5.0.0
- svelte-check: ^4.0.0
- svelte-remixicon: ^2.8.0
- tailwindcss: ^4.1.18
- typescript: ~5.6.2
- vite: ^6.0.3

### Rust Dependencies
- tauri: 2
- tauri-plugin-opener: 2
- serde: 1 (with derive)
- serde_json: 1
- xcap: 0.7.1
- enigo: 0.6.1
- arboard: 3.6.1
- regex: 1.12.2
- thiserror: 2.0.17
- anyhow: 1.0.100
- windows: 0.62.2 (with features)
- windows-core: 0.62.2
- microseh: 1.1.2
- tauri-plugin-store: 2
- async-openai: 0.31.1 (with types)
- anyhow_serde: 1.0.101
- tauri-plugin-devtools: 2.0.1

## Package Management
- **Frontend**: pnpm 10.24.0+

## Other
- License: MIT
- Operating System Support: Windows (inferred from windows crate)

# Agent Instructions
- If user references a new thing that is worth noting (such as a new UI library), remember to update this file.
- Use `pnpm` instead of `npm`.
- To use icons, import from `svelte-remixicon`.
- DaisyUI is available for UI components.
- Always do check only (such as `cargo check`, `pnpm svelte-check`), do not build.
