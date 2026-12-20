import { Component, inject } from "@angular/core";
import {
  Router,
  NavigationEnd,
  RouterLink,
  RouterLinkActive,
  RouterOutlet,
} from "@angular/router";
import { Site, call, message } from "./api";
import { Icon } from "./icon";
@Component({
  selector: "mc-root",
  imports: [RouterOutlet, RouterLink, RouterLinkActive, Icon],
  template: `
    <header class="mast">
      <div class="mast-inner">
        <a class="brand" routerLink="/"
          ><img src="logo.svg" alt="" width="35" height="35" />Maggot Collect</a
        >
        @if (!publicForm) {
          <nav>
            <a
              routerLink="/"
              routerLinkActive="active"
              [routerLinkActiveOptions]="{ exact: true }"
              >新建收集器</a
            >
            <a
              routerLink="/mine"
              routerLinkActive="active"
              [class.managing]="managing"
              >我的收集器</a
            >
            <a routerLink="/docs" routerLinkActive="active">使用文档</a>
          </nav>
          <div class="user-zone relative">
            @if (site.profile().user; as u) {
              <button class="user-btn" (click)="menu = !menu">
                <span class="avatar">{{
                  u.name.substring(0, 1).toUpperCase()
                }}</span
                ><span class="username">{{ u.name }}</span
                ><mc-icon name="down" />
              </button>
              @if (menu) {
                <div class="dismiss" (click)="menu = false"></div>
                <div class="popup right" (click)="menu = false">
                  @if (u.admin) {
                    <a routerLink="/settings"
                      ><mc-icon name="spark" />整站 AI 配置</a
                    >
                  }
                  <a
                    href="https://iam.shitpool.click/"
                    target="_blank"
                    rel="noopener"
                    ><mc-icon name="user" />IAM 账号中心</a
                  >
                  <button (click)="logout()">
                    <mc-icon name="login" />退出本站
                  </button>
                </div>
              }
            } @else {
              <button class="secondary login" (click)="site.login()">
                <mc-icon name="user" />登录<span> IAM</span>
              </button>
            }
          </div>
        } @else {
          <span class="fill-label"><mc-icon name="lock" />填写收集器</span>
        }
      </div>
    </header>
    <router-outlet />
    <footer>
      <span>© Maggot Collect</span
      ><a href="https://status.shitpool.click" target="_blank" rel="noopener"
        ><mc-icon name="status" />服务状态</a
      ><a
        href="https://github.com/Xiangrui2026/maggot-collect"
        target="_blank"
        rel="noopener"
        >GitHub</a
      >
    </footer>
    @if (site.toast()) {
      <div class="toast" role="status">{{ site.toast() }}</div>
    }
  `,
})
export class App {
  site = inject(Site);
  router = inject(Router);
  menu = false;
  publicForm = location.pathname.startsWith("/f/");
  managing = false;
  constructor() {
    this.router.events.subscribe((e) => {
      if (e instanceof NavigationEnd) {
        this.publicForm = e.urlAfterRedirects.startsWith("/f/");
        this.managing = e.urlAfterRedirects.startsWith("/manage/");
        this.menu = false;
      }
    });
  }
  async logout() {
    try {
      await call("logout", {});
      location.assign("/");
    } catch (e) {
      this.site.notice(message(e));
    }
  }
}
