# 前端

基于 [Fuwari](https://github.com/saicaca/fuwari)（提交 6d39b0d，MIT 许可）。外观、布局和动画都是原版的。

和原版不同的地方：

- 页面在访问时生成（`output: "server"`），内容来自 `api/`，见 `src/utils/api-server.ts`。
- 新增页面：`projects`、`gallery`、`console`。新增组件：`Comments.svelte`。
- 后台在 `src/console/`，只在 `/console/` 加载。
- 搜索用 API，不用 Pagefind。
- 不使用内联脚本，因为网站的 Content-Security-Policy 不允许。Svelte 组件由
  `src/islands/` 挂载，图标在构建时打包（`src/plugins/vite-icons.ts`）。
- Astro 5 换成了 Astro 7，Svelte 等依赖也更新过。

站点名称、头像、签名、主题色等在后台改；导航栏和每页文章数在 `src/config.ts`。

| 命令 | 作用 |
| --- | --- |
| `pnpm dev` | 开发服务器 `localhost:4321`，`/api` 和 `/media` 转发到 `127.0.0.1:18232` |
| `pnpm check` | 类型检查 |
| `pnpm lint`、`pnpm format` | 代码检查、格式化 |
| `pnpm build` | 生产构建，输出到 `dist/` |
