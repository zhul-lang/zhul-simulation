import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const rawBase = process.env.ASTRO_BASE || '/';
const base = rawBase.endsWith('/') ? rawBase : `${rawBase}/`;

const zlGrammar = JSON.parse(
  readFileSync(fileURLToPath(new URL('./src/grammars/zl.tmLanguage.json', import.meta.url)), 'utf8'),
);

/**
 * 自动为 Markdown 中的站内根相对链接（如 `/guide/getting-started`）加上 Astro `base` 前缀，
 * 确保本地预览（`/`）与 GitHub Pages（`/zhul-simulation/`）都能零死链跳转。
 */
function remarkPrefixBase() {
  return (tree) => {
    if (base === '/') return;
    const prefix = base.replace(/\/$/, '');
    const visit = (node) => {
      if (node && typeof node === 'object') {
        if (node.type === 'link' && typeof node.url === 'string') {
          if (node.url.startsWith('/') && !node.url.startsWith('//') && !node.url.startsWith(base)) {
            node.url = `${prefix}${node.url}`;
          }
        }
        if (Array.isArray(node.children)) {
          for (const child of node.children) visit(child);
        }
      }
    };
    visit(tree);
  };
}

export default defineConfig({
  site: 'https://zhul-lang.github.io',
  base,
  markdown: {
    remarkPlugins: [remarkPrefixBase],
  },
  integrations: [
    starlight({
      title: 'zhul-simulation',
      description: '面向嵌入式固件的多架构指令级与电路级仿真平台（zs）',
      defaultLocale: 'root',
      locales: {
        root: {
          label: '简体中文',
          lang: 'zh-CN',
        },
      },
      logo: {
        src: './src/assets/logo.svg',
        replacesTitle: false,
      },
      favicon: '/logo.svg',
      social: {
        github: 'https://github.com/zhul-lang/zhul-simulation',
      },
      customCss: ['./src/styles/custom.css'],
      expressiveCode: {
        themes: ['github-dark', 'github-light'],
        shiki: {
          langs: [zlGrammar],
        },
        styleOverrides: {
          borderRadius: '0.65rem',
        },
      },
      editLink: {
        baseUrl: 'https://github.com/zhul-lang/zhul-simulation/edit/main/docs-site/',
      },
      sidebar: [
        {
          label: '指南',
          items: [
            { label: '简介', slug: 'guide' },
            { label: '安装与 5 分钟上手', slug: 'guide/getting-started' },
            { label: '内置示例导览', slug: 'guide/examples' },
          ],
        },
        {
          label: '桌面端 GUI',
          items: [
            { label: '原理图编辑器总览', slug: 'gui' },
            { label: '实时仿真与逻辑分析仪', slug: 'gui/live-simulation', badge: { text: '实时', variant: 'tip' } },
          ],
        },
        {
          label: '仿真内核与电路',
          items: [
            { label: '多架构执行核矩阵', slug: 'cores' },
            { label: '片上外设与总线时序', slug: 'cores/peripherals' },
            { label: '电气求解器 zs-net', slug: 'cores/circuit-solver' },
          ],
        },
        {
          label: '元器件生态',
          items: [
            { label: '内置元器件与 1U 网格规范', slug: 'components' },
            { label: '开发元器件包与表面协议', slug: 'components/authoring' },
          ],
        },
        {
          label: '命令行与 CI 回归',
          items: [
            { label: 'zs 命令行参考', slug: 'cli' },
            { label: '自动化测试与断言', slug: 'cli/testing' },
          ],
        },
        {
          label: '参考',
          items: [
            { label: '文件格式与数据契约', slug: 'reference' },
            { label: '诊断码速查', slug: 'reference/diagnostics' },
          ],
        },
      ],
    }),
  ],
});
