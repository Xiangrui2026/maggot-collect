import { Component, OnInit, inject } from "@angular/core";
import { FormsModule } from "@angular/forms";
import { Site, call, message } from "./api";
import { Icon } from "./icon";
type Config = {
  thinking: string;
  provider: string;
  model: string;
  endpoint: string;
};
@Component({
  selector: "mc-settings",
  imports: [FormsModule, Icon],
  template: ` <main class="narrow">
    <section class="card">
      <div class="bar">
        <h2><mc-icon name="spark" />整站 AI 配置</h2>
      </div>
      <div class="pad stack">
        @if (!site.loaded()) {
          <p>正在验证权限…</p>
        } @else if (!allowed) {
          <p>仅已完成二次验证的 iam-admin 可以查看和更改模型服务。</p>
          <button class="primary" (click)="site.login('/settings', true)">
            通过 IAM 二次验证
          </button>
        } @else {
          <p class="muted">
            {{
              active
                ? "已启用。仅调整强度时可留空密钥。"
                : "尚未启用。此配置用于所有收集器。"
            }}密钥加密保存在服务端，保存后无法查看。
          </p>
          <label for="provider">服务商</label
          ><select
            [(ngModel)]="config.provider"
            id="provider"
            (ngModelChange)="
              config.endpoint = '';
              config.model = '';
              key = '';
              config.thinking = $event === 'deepseek' ? 'off' : 'default'
            "
          >
            <option value="deepseek">DeepSeek</option>
            <option value="openai">OpenAI</option>
            <option value="anthropic">Anthropic</option>
            <option value="custom">OpenAI 兼容服务</option>
          </select>
          @if (config.provider === "custom") {
            <label for="endpoint">API 基础地址</label
            ><input
              id="endpoint"
              [(ngModel)]="config.endpoint"
              placeholder="https://api.example.com/v1"
            />
            <small
              >仅支持公网 HTTPS 域名的标准端口，自动追加
              /chat/completions。</small
            >
          }
          <label for="model">模型名称</label
          ><input
            id="model"
            [(ngModel)]="config.model"
            placeholder="填写服务商提供的模型 ID"
            maxlength="160"
          />
          <label for="thinking">思考强度</label>
          <select id="thinking" [(ngModel)]="config.thinking">
            <option value="default">模型默认</option>
            <option value="off">关闭</option>
            <option value="low">低</option>
            <option value="medium">中</option>
            <option value="high">高</option>
          </select>
          <small
            >编排、提取和汇总均使用此设置。较高强度可能增加耗时和费用。
            @if (config.provider === "deepseek") {
              DeepSeek 的低、中、高均为开启。
            }
            明确拒绝思考参数时将尝试使用模型默认设置。</small
          >
          <label for="secret">API Key</label
          ><input
            id="secret"
            type="password"
            autocomplete="new-password"
            [(ngModel)]="key"
            [placeholder]="active ? '仅换模型、地址或密钥时需填写' : '输入密钥'"
          />
          <p class="notice">
            连接测试会向已保存的服务发出一次简短请求，可能产生费用。切换服务前请确认数据接收方。
          </p>
          @if (phase) {
            <div class="ai-wait" role="status">
              <progress aria-label="测试连接中"></progress>{{ phase }}
            </div>
          }
          <div class="actions">
            @if (active) {
              <button class="secondary" [disabled]="busy" (click)="remove()">
                停用并删除密钥</button
              ><button class="secondary" [disabled]="busy" (click)="test()">
                测试已保存配置
              </button>
            }
            <button
              class="primary"
              (click)="save()"
              [disabled]="
                busy ||
                (!key.trim() && !sameModel) ||
                !config.model.trim() ||
                (config.provider === 'custom' && !config.endpoint.trim())
              "
            >
              保存配置
            </button>
          </div>
        }
        @if (error) {
          <p class="error" role="alert">{{ error }}</p>
        }
      </div>
    </section>
  </main>`,
})
export class Settings implements OnInit {
  site = inject(Site);
  phase = "";
  saved?: Config;
  get sameModel() {
    return (
      !!this.saved &&
      this.saved.provider === this.config.provider &&
      this.saved.model === this.config.model &&
      this.saved.endpoint === this.config.endpoint
    );
  }
  config: Config = {
    thinking: "off",
    provider: "deepseek",
    endpoint: "",
    model: "",
  };
  key = "";
  busy = false;
  active = false;
  error = "";
  get allowed() {
    const u = this.site.profile().user;
    return u?.admin && u.strong;
  }
  async ngOnInit() {
    await this.site.ready;
    if (!this.allowed) return;
    try {
      const data = await call<{ config: Config | null }>("admin/ai");
      this.active = !!data.config;
      this.saved = data.config ?? undefined;
      if (data.config) this.config = { ...data.config };
    } catch (e) {
      this.error = message(e);
    }
  }
  async action(f: () => Promise<string>) {
    this.busy = true;
    this.error = "";
    try {
      this.site.notice(await f());
      this.key = "";
      await this.site.refresh();
      await this.ngOnInit();
    } catch (e) {
      this.error = message(e);
    } finally {
      this.busy = false;
      this.phase = "";
    }
  }
  save() {
    this.action(async () => {
      await call("admin/ai", { ...this.config, key: this.key.trim() }, "PUT");
      return "已保存整站 AI 配置";
    });
  }
  remove() {
    if (confirm("停用后，全站智能处理将暂停。确认删除 API Key？"))
      this.action(async () => {
        await call("admin/ai", undefined, "DELETE");
        return "已停用 AI 服务";
      });
  }
  test() {
    this.action(async () => {
      this.phase = "等待模型响应";
      const data = await call<{ streamed: boolean; thinkingFallback: boolean }>(
        "admin/ai/test",
        {},
        "POST",
        (label) => (this.phase = label),
      );
      if (data.thinkingFallback) return "连接成功，接口已改用模型默认强度";
      return data.streamed ? "流式连接成功" : "连接成功，服务返回完整响应";
    });
  }
}
