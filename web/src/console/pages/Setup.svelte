<script lang="ts">
import { authApi } from "@utils/api-client";
import qrcode from "qrcode-generator";
import type { SetupInfo } from "@/types/api";
import { Notice } from "../notice.svelte";
import RecoveryCodes from "../parts/RecoveryCodes.svelte";

const notice = new Notice();
let info = $state<SetupInfo | null>(null);
let password = $state("");
let again = $state("");
let code = $state("");
let codes: string[] = $state([]);

// The token is in the fragment, so that it never reaches a server log. Take it
// out of the address bar and the history at once.
const token = location.hash.slice(1);
history.replaceState(null, "", location.pathname);

notice.run(async () => {
	if (!token) throw new Error("链接不完整，请在服务器上重新生成设置链接。");
	info = await authApi.setupStart(token);
});

const qr = $derived(info ? qrPath(info.totpUri) : null);

/** Drawn here, so that the secret stays in this browser. */
function qrPath(text: string) {
	const qr = qrcode(0, "M");
	qr.addData(text);
	qr.make();
	const size = qr.getModuleCount();
	let path = "";
	for (let y = 0; y < size; y++) {
		for (let x = 0; x < size; x++) {
			if (qr.isDark(y, x)) path += `M${x} ${y}h1v1h-1z`;
		}
	}
	return { path, size };
}

function submit(event: SubmitEvent) {
	event.preventDefault();
	notice.run(async () => {
		if (password !== again) throw new Error("两次输入的密码不一样。");
		const body = { token, password, code: code.trim() };
		({ codes } = await authApi.setupFinish(body));
		password = again = code = "";
	});
}
</script>

<div class="card-base max-w-lg mx-4 md:mx-auto my-[8vh] p-8">
    {#if codes.length > 0}
        <h1 class="title-mark !text-2xl before:!top-[0.6rem] mb-4">设置完成</h1>
        <p class="text-75">这是 {codes.length} 条恢复码。手机不在身边时，可以用一条代替验证码登录，每条只能用一次。现在就存到安全的地方，离开这个页面后不会再显示。</p>
        <RecoveryCodes {codes} />
        <!-- A full page load: the session starts afresh. -->
        <a href="/console/" target="_self" class="button-solid mt-4">进入后台</a>
    {:else}
        <h1 class="title-mark !text-2xl before:!top-[0.6rem] mb-4">设置后台账号</h1>
        {#if info && qr}
            <form class="flex flex-col gap-4" onsubmit={submit}>
                <label class="text-sm text-50">用户名
                    <input class="field" value={info.username} autocomplete="username" readonly>
                </label>
                <label class="text-sm text-50">密码，至少 12 个字符
                    <input class="field" type="password" bind:value={password} autocomplete="new-password" minlength="12" required>
                </label>
                <label class="text-sm text-50">再输一次密码
                    <input class="field" type="password" bind:value={again} autocomplete="new-password" required>
                </label>
                <p class="text-75">用身份验证器（例如 Google Authenticator、1Password）扫描二维码，或手动输入下面的密钥。</p>
                <svg viewBox="-4 -4 {qr.size + 8} {qr.size + 8}" role="img" aria-label="身份验证器二维码" class="w-56 self-center rounded-xl bg-white" shape-rendering="crispEdges">
                    <path d={qr.path} fill="black" />
                </svg>
                <code class="self-center text-center text-75 break-all">{info.totpSecret.match(/.{1,4}/g)?.join(" ")}</code>
                <label class="text-sm text-50">验证器上显示的 6 位数
                    <input class="field" bind:value={code} inputmode="numeric" autocomplete="one-time-code" minlength="6" maxlength="6" required>
                </label>
                <button type="submit" class="button-solid" disabled={notice.busy}>{notice.busy ? "保存中…" : "完成设置"}</button>
            </form>
        {/if}
        {#if notice.text}<p role="alert" class="mt-4 text-red-600 dark:text-red-400">{notice.text}</p>{/if}
    {/if}
</div>
