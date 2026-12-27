# 前端

Astro（在访问时生成页面）+ Svelte（评论、搜索、后台）。最初由
[Fuwari](https://github.com/saicaca/fuwari)（提交 6d39b0d，MIT 许可）改写而来，外观已经换掉。

| 位置 | 内容 |
| --- | --- |
| `src/pages/` | 页面，内容来自 `api/`，见 `src/utils/api-server.ts` |
| `src/styles/tokens.css` | 颜色和字体，浅色、深色各一套 |
| `src/styles/site.css` | 公开页面的样式 |
| `src/styles/motion.css` | 公开页面的动画，设备要求减少动态时全部停用 |
| `src/styles/base.css` | 公开页面、评论和后台共用的样式 |
| `src/drawings/` | 首页的插画；没有封面的作品也从里面选一张 |
| `src/i18n/` | 三种语言的界面文字，以及按设备选语言的规则（nginx 里有同样的一份，要一起改） |
| `src/console/` | 后台，只在 `/console/` 加载 |

不使用内联脚本，因为网站的 Content-Security-Policy 不允许。Svelte 组件由
`src/islands/` 挂载，图标在构建时打包（`src/plugins/vite-icons.ts`）。

| 命令 | 作用 |
| --- | --- |
| `pnpm dev` | 开发服务器 `localhost:4321`，`/api` 和 `/media` 转发到 `127.0.0.1:18232` |
| `pnpm check` | 类型检查 |
| `pnpm lint`、`pnpm format` | 代码检查、格式化 |
| `pnpm build` | 生产构建，输出到 `dist/` |
