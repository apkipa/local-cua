import { load } from '@tauri-apps/plugin-store';

// 这里的 'black' 就是 DaisyUI 内置的 AMOLED 纯黑主题
export type Theme = 'light' | 'black' | 'system';

// AMOLED 纯黑模式的核心逻辑
class ThemeManager {
    // 使用 $state 声明响应式状态
    current = $state<Theme>('system');
    
    private store: Awaited<ReturnType<typeof load>> | null = null;
    private readonly STORE_PATH = 'app-store.json';
    private readonly KEY = 'theme';

    constructor() {
        this.init();
    }

    async init() {
        // 1. 初始化 Tauri Store
        try {
            this.store = await load(this.STORE_PATH);
            const saved = await this.store.get<Theme>(this.KEY);
            if (saved) {
                this.current = saved;
            }
        } catch (e) {
            console.error('Failed to load theme from store:', e);
        }

        // 2. 监听系统变化（当设置为 system 时）
        const mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
        mediaQuery.addEventListener('change', (e) => {
            if (this.current === 'system') {
                this.updateDOM(e.matches ? 'black' : 'light');
            }
        });

        // 3. 应用初始状态
        this.apply();
    }

    // 设置新主题
    async set(theme: Theme) {
        this.current = theme;
        this.apply();
        
        // 持久化保存
        if (this.store) {
            await this.store.set(this.KEY, theme);
            await this.store.save(); // 必须显式调用 save 写入磁盘
        }
    }

    // 计算并应用主题
    private apply() {
        console.log('Applying theme:', this.current);
        if (this.current === 'system') {
            const isSystemDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
            // 系统暗色时，使用 'black' 主题
            this.updateDOM(isSystemDark ? 'black' : 'light');
        } else {
            this.updateDOM(this.current);
        }
    }

    // 更新 DOM class
    private updateDOM(mode: 'light' | 'black') {
        const root = document.documentElement;
        // DaisyUI 切换方式
        root.setAttribute('data-theme', mode);
        
        // 可选：同时也加上 class="dark"，以防你有些地方混用了原生 Tailwind 的 dark: 写法
        if (mode === 'black') {
            root.classList.add('dark');
        } else {
            root.classList.remove('dark');
        }
    }
}

// 导出单例
export const themeManager = new ThemeManager();
