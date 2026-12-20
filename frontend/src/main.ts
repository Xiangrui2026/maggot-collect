import { bootstrapApplication } from "@angular/platform-browser";
import { provideZoneChangeDetection } from "@angular/core";
import { provideRouter, withInMemoryScrolling } from "@angular/router";
import { App } from "./app";
import { EditorPage } from "./editor";
bootstrapApplication(App, {
  providers: [
    provideZoneChangeDetection(),
    provideRouter(
      [
        { path: "", component: EditorPage },
        {
          path: "f/:id",
          loadComponent: () => import("./fill").then((m) => m.Fill),
        },
        {
          path: "mine",
          loadComponent: () => import("./mine").then((m) => m.Mine),
        },
        {
          path: "manage/:id",
          loadComponent: () => import("./manage").then((m) => m.Manage),
        },
        {
          path: "settings",
          loadComponent: () => import("./settings").then((m) => m.Settings),
        },
        {
          path: "docs",
          loadComponent: () => import("./docs").then((m) => m.Docs),
        },
        { path: "**", redirectTo: "" },
      ],
      withInMemoryScrolling({
        scrollPositionRestoration: "enabled",
        anchorScrolling: "enabled",
      }),
    ),
  ],
}).catch(console.error);
