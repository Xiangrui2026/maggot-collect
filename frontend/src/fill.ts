import { Component, OnInit, inject, ViewChild, OnDestroy } from "@angular/core";
import { FormsModule } from "@angular/forms";
import { ActivatedRoute } from "@angular/router";
import { call, Block, message } from "./api";
import { Fields } from "./fields";
import { Icon } from "./icon";
@Component({
  selector: "mc-fill",
  imports: [Fields, FormsModule, Icon],
  template: ` <main class="narrow">
    @if (loading) {
      <p>正在读取收集器…</p>
    } @else if (!open) {
      <div class="card pad center">
        <h2>{{ title || "链接不可用" }}</h2>
        <p>{{ error || "该收集器已暂停接收答卷。" }}</p>
      </div>
    } @else if (number) {
      <div class="card pad center">
        <div class="done"><mc-icon name="check" /></div>
        <h1>提交成功</h1>
        <p>答卷编号 {{ number }}，已提交给发布者处理。</p>
        <p class="muted">{{ title }}</p>
        <a href="" class="secondary" (click)="$event.preventDefault(); again()"
          >再填一份</a
        >
      </div>
    } @else {
      @if (blocks.length) {
        <div class="card public-sheet" [attr.inert]="busy ? '' : null">
          <mc-fields
            [title]="title"
            [blocks]="blocks"
            [aiFields]="aiFields"
            #form
          />
          <div class="sendbar">
            @if (error && token) {
              <p role="alert" class="error">{{ error }}</p>
            }
            <button
              class="primary wide"
              (click)="submit()"
              [disabled]="busy || !token"
            >
              {{ busy ? "正在提交…" : "提交" }}
            </button>
          </div>
        </div>
      }
      @if (!token && !protectedForm) {
        <div class="card pad stack">
          <p class="error">{{ error }}</p>
          <button class="primary" (click)="ngOnInit()">重新获取填写权限</button>
        </div>
      } @else if (!token) {
        <div [class.scrim]="blocks.length">
          <section class="card gate">
            <div class="cover">
              <h2>{{ title }}</h2>
              <p>需要填写密码</p>
            </div>
            <form (ngSubmit)="unlock()" class="pad stack">
              <label for="gate">填写密码</label>
              <div class="password">
                <mc-icon name="lock" /><input
                  id="gate"
                  name="password"
                  type="password"
                  required
                  [(ngModel)]="password"
                  placeholder="请输入发布者提供的密码"
                  autocomplete="off"
                />
              </div>
              @if (error) {
                <p role="alert" class="error">{{ error }}</p>
              }
              <button class="primary wide" [disabled]="busy || !password">
                {{
                  busy ? "正在验证…" : blocks.length ? "重新验证" : "开始填写"
                }}
                <mc-icon name="next" />
              </button>
            </form>
          </section>
        </div>
      }
      @if (busy && token) {
        <div class="scrim">
          <section class="modal">
            <h2>
              {{ pct === 100 ? "正在保存答卷" : "正在上传" }} · {{ pct }}%
            </h2>
            <progress max="100" [value]="pct"></progress>
            <p>提交完成前请勿关闭此页。</p>
            @if (pct !== 100) {
              <button class="secondary" (click)="xhr?.abort()">取消上传</button>
            }
          </section>
        </div>
      }
    }
  </main>`,
})
export class Fill implements OnInit, OnDestroy {
  id = inject(ActivatedRoute).snapshot.paramMap.get("id")!;
  title = "";
  open = false;
  protectedForm = true;
  loading = true;
  token = "";
  password = "";
  number = 0;
  error = "";
  blocks: Block[] = [];
  aiFields: string[] = [];
  busy = false;
  pct = 0;
  xhr?: XMLHttpRequest;
  @ViewChild("form") form?: Fields;
  async ngOnInit() {
    try {
      const d = await call<{
        title: string;
        active: boolean;
        protected: boolean;
      }>("fill/" + this.id);
      this.title = d.title;
      this.open = d.active;
      this.protectedForm = d.protected;
      if (this.open && !this.protectedForm) await this.unlock();
      document.title = d.title + " · Maggot Collect";
    } catch (e) {
      this.error = message(e);
    } finally {
      this.loading = false;
    }
  }
  async unlock() {
    this.busy = true;
    this.error = "";
    try {
      const d = await call<{
        token: string;
        blocks: Block[];
        aiFields: string[];
      }>("fill/" + this.id + "/unlock", { password: this.password });
      this.token = d.token;
      this.password = "";
      if (!this.blocks.length) {
        this.blocks = d.blocks;
        this.aiFields = d.aiFields;
      }
    } catch (e) {
      this.error = message(e);
    } finally {
      this.busy = false;
    }
  }
  submit() {
    const data = this.form?.payload();
    if (!data || this.busy) return;
    this.error = "";
    this.busy = true;
    this.pct = 0;
    const xhr = (this.xhr = new XMLHttpRequest());
    xhr.open("POST", "/api/fill/" + this.id + "/submit");
    xhr.setRequestHeader("X-Collect", "1");
    xhr.setRequestHeader("X-Ticket", this.token);
    xhr.responseType = "json";
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) this.pct = Math.floor((e.loaded / e.total) * 100);
    };
    xhr.onload = () => {
      if (xhr.status === 200 && xhr.response?.ok) {
        this.number = xhr.response.number;
        this.token = "";
        this.blocks = [];
        window.scrollTo(0, 0);
      } else {
        if (xhr.status === 401) this.token = "";
        this.error = xhr.response?.error || "提交失败，请检查内容后重试";
      }
    };
    xhr.onabort = () => (this.error = "已取消上传，填写内容仍在本页。");
    xhr.onerror = () => (this.error = "连接中断，请检查网络后重试。");
    xhr.onloadend = () => (this.busy = false);
    xhr.send(data);
  }
  again() {
    this.number = 0;
    this.error = "";
    this.ngOnInit();
  }
  ngOnDestroy() {
    this.xhr?.abort();
    document.title = "Maggot Collect · 收集器";
  }
}
