# zongruichd.cn

ZONGRUICHD 的个人网站：介绍自己和作品，也放文章和图片。前端用 Astro，后端用 Rust 写，
所有文字都在网页后台里改。自托管在自己的服务器上。

## 目录

| 目录 | 内容 |
| --- | --- |
| `web/` | 前端：Astro + Svelte + Tailwind。公开页面和后台（`/console/`） |
| `api/` | 后端：Rust（axum + SQLite）。API、登录、定时发布、RSS、sitemap、维护命令 |
| `deploy/` | 服务器部署：初始化脚本、发布脚本、systemd、nginx、备份 |

内容从 API 读取，所以在后台保存后不用重新构建。

## 页面

| 地址 | 内容 | 在后台哪里改 |
| --- | --- | --- |
| `/` | 自我介绍、作品、其他网站、最近的文章 | 站点设置 |
| `/posts/<链接名>/` | 文章和评论 | 文章、评论 |
| `/archive/` | 全部文章，可按标签筛选 | 自动生成 |
| `/projects/` | 作品 | 作品 |
| `/gallery/` | 图库，有图片时导航里才显示 | 图库 |
| `/status/` | 各项服务的状态、90 天可用率和中断记录 | 服务监控 |
| `/console/` | 后台 | |
| `/rss.xml`、`/sitemap.xml` | 订阅和站点地图 | 自动生成 |

页面有简体中文、繁體中文和 English 三种语言，地址相同。默认跟随设备语言，访客也可以在右上角
自己选，选择存在 `zr_lang` cookie 里。首页和作品的译文在后台填写，没填的显示简体原文；
文章保持原文，后台只有简体。

旧地址 `/articles/…` 和 `/about/` 会跳转到新地址，旧的 RSS 地址继续可用。

## 运行方式

```
访客 ─▶ Cloudflare（HTTPS、CDN）─▶ Cloudflare Tunnel ─▶ cloudflared（服务器上）
      ─▶ nginx 127.0.0.1:18080 ─┬─ /_astro、/assets、/media：直接读磁盘
                                ├─ /api、RSS、sitemap：Rust 127.0.0.1:18232
                                └─ 其他页面：Astro 127.0.0.1:18233（从 Rust 取数据）
```

服务器上没有对公网开放的新端口。

| 路径 | 用途 |
| --- | --- |
| `/srv/zongrui/repo.git` | Git 仓库（推送目标） |
| `/srv/zongrui/releases/<时间>-<提交>` | 每次发布一个目录，保留最近 5 个 |
| `/srv/zongrui/current` | 指向正在运行的发布 |
| `/srv/zongrui/node`、`rust`、`cargo-target` | 本站自用的 Node、Rust 和编译缓存 |
| `/var/lib/zongrui/db/site.db` | 数据库 |
| `/var/lib/zongrui/media/` | 上传的图片（WebP） |
| `/var/lib/zongrui/deploy-backups/` | 每次发布前的数据库副本，保留 10 个 |
| `/etc/zongrui/site.env` | 网站配置和密钥 |
| `/etc/zongrui/restic.env` | R2 备份凭据 |

systemd：`zongrui.service`（API）、`zongrui-web.service`（页面）、
`zongrui-backup.timer`（每晚 03:20 备份到 R2）、`zongrui-restore-check.timer`（每月 1 日恢复演练）。
定时发布由 API 自己完成，每 30 秒检查一次。
服务监控也由 API 完成，每分钟一次；监控哪些服务只存在数据库里。
首页的 GitHub 动态每 10 分钟更新一次，用户名在站点设置里填；不用令牌，只读公开信息，
GitHub 限制次数时等它恢复再问。

## 发布

```bash
git push deploy main
```

服务器收到推送后：导出这个提交 → 编译后端 → 构建前端 → 备份数据库 → 数据库迁移 →
切换 `current` → 重启 → 健康检查。新版本起不来就自动切回上一版。
整个过程的输出直接显示在 `git push` 的终端里。

第一次在新电脑上推送前：

```bash
git remote add deploy zongrui@<服务器>:/srv/zongrui/repo.git
```

`zongrui` 这个账号只能用 Git（git-shell），不能登录 shell。

手动重新发布某个提交、或者回滚：

```bash
sudo zongrui-deploy <提交或分支>
```

### 从 Python 版升级（只需一次）

服务器上还没有 Rust，发布脚本也是旧的，要先在服务器上更新它们。这一步不影响正在运行的网站：

```bash
mkdir -p /root/zongrui-setup
sudo -u zongrui git --git-dir /srv/zongrui/repo.git archive <提交> deploy | tar -x -C /root/zongrui-setup
cd /root/zongrui-setup/deploy && bash bootstrap.sh <部署公钥>.pub
```

`<提交>` 要先推送到 `deploy` 的其他分支（不会触发发布）。之后 `git push deploy main`；
这个仓库的历史是重新开始的，所以第一次要加 `--force`，旧提交先在服务器上留一个分支。
数据库沿用原来的，表结构不变。新版本起不来时会自动换回 Python 版；
但成功之后，`zongrui-deploy` 不能再发布 Python 版的旧提交。

## 后台账号

```bash
sudo zongrui-admin create-admin zongrui    # 打印一次性设置链接，30 分钟有效
sudo zongrui-admin reset-admin zongrui     # 忘记密码
sudo zongrui-admin list-admins
```

在设置链接里选密码，之后用用户名和密码登录。同一来源短时间内多次输错，会暂停登录。

## 常用排查

```bash
systemctl status zongrui zongrui-web
journalctl -u zongrui -u zongrui-web -n 100
curl -s http://127.0.0.1:18232/health
tail -f /www/wwwlogs/zongrui.org.error.log
journalctl -u zongrui-backup -n 50
```

## 本地开发

需要 Rust、Node 22 以上和 [pnpm](https://pnpm.io)。

```bash
# 后端，监听 127.0.0.1:18232，数据放在 api/data/
cd api
cp dev.env.example dev.env
set -a; . ./dev.env; set +a
mkdir -p data/media
cargo run -- create-admin me       # 打印设置链接，前端启动后打开
cargo run -- serve

# 前端，打开 http://localhost:4321
cd web
pnpm install
pnpm dev
```

提交前：

```bash
cd api && cargo fmt --check && cargo clippy --all-targets && cargo test
cd web && pnpm lint && pnpm check && pnpm build
```

所有设置都是 `ZR_` 开头的环境变量，见 [site.env.example](deploy/site.env.example)
和 [config.rs](api/src/config.rs)。

## 许可

`web/` 由 [Fuwari](https://github.com/saicaca/fuwari) 改写而来，按 MIT 许可使用，见 [web/LICENSE](web/LICENSE)。文章和图片保留所有权利。
