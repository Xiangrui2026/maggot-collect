import { Component, Input } from "@angular/core";

const paths: Record<string, string> = {
  plus: "M12 5v14M5 12h14",
  close: "m6 6 12 12M6 18 18 6",
  check: "m4 12 5 5L20 6",
  down: "m6 9 6 6 6-6",
  back: "m11 5-7 7 7 7M4 12h16",
  right: "m9 6 6 6-6 6",
  next: "m13 5 7 7-7 7M4 12h16",
  edit: "m4 16 12-12q2-2 4 0t0 4L8 20l-5 1zM14 6l4 4",
  login: "m10 7 5 5-5 5M3 12h12M14 3h5q2 0 2 2v14q0 2-2 2h-5",
  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21a8 7 0 0 1 16 0",
  book: "M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1v14",
  grid: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  send: "M3 11 21 3l-7 18-3.5-7.5ZM10.5 13.5 21 3",
  copy: "M9 9h12v12H9zM15 5V3H3v12h2",
  lock: "M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2M7 10V7a5 5 0 1 1 10 0v3m-5 5v2",
  eye: "M2 12Q6 5 12 5T22 12Q18 19 12 19T2 12M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  code: "m7 7-5 5 5 5M17 7l5 5-5 5M14 4l-4 16",
  folder: "M3 6q0-2 2-2h5l3 3h6q2 0 2 2v9q0 2-2 2H5q-2 0-2-2zM3 10h18",
  file: "M6 2h8l5 5v15H5V2ZM14 2v6h5M9 12h6M9 16h6",
  box: "m12 2 10 5v10l-10 5-10-5V7zM2 7l10 5 10-5M12 12v10M7 4.5l10 5",
  spark:
    "M10 3Q9 11 2 12q7 1 8 9 1-8 8-9-7-1-8-9ZM19 2v6m-3-3h6M19 17v4m-2-2h4",
  upload: "M12 16V3m-5 5 5-5 5 5M3 15v4q0 2 2 2h14q2 0 2-2v-4",
  download: "M12 3v13m-5-5 5 5 5-5M3 15v4q0 2 2 2h14q2 0 2-2v-4",
  link: "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L12 5M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7L12 19",
  refresh: "M20 6v5h-5M4 18v-5h5M5 8a8 8 0 0 1 15 3M4 13a8 8 0 0 0 15 3",
  list: "M9 5h12M9 12h12M9 19h12M3 5h1M3 12h1M3 19h1",
  numbers: "M9 6h12M9 17h12M3 4h1v4M2 15q3-2 3 0l-3 4h3",
  bold: "M6 4h7a4 4 0 0 1 0 8H6zm0 8h8a4 4 0 0 1 0 8H6z",
  italic: "M11 4h8M5 20h8M15 4 9 20",
  strike: "M17 6Q16 3 12 3T7 7q0 3 5 5t5 5q0 4-5 4t-6-4M3 12h18",
  trash: "M3 6h18M9 6V3h6v3m-10 0 1 15h12l1-15m-9 4v7m4-7v7",
  phone: "M7 2h10q1 0 1 1v18q0 1-1 1H7q-1 0-1-1V3q0-1 1-1M11 18h2",
  screen: "M3 4h18v13H3zM12 17v4m-4 0h8",
  layers: "m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5",
  info: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0M12 11v5m0-9v.5",
  table: "M3 4h18v16H3zM3 9h18M3 14h18M9 9v11M15 9v11",
  status: "M2 12h5l3-9 4 18 3-9h5",
  pause: "M8 5v14M16 5v14",
  play: "M6 4v16l14-8z",
  menu: "M3 6h18M3 12h18M3 18h18",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 6 6",
};
@Component({
  selector: "mc-icon",
  template: `<svg
    aria-hidden="true"
    viewBox="0 0 24 24"
    width="100%"
    height="100%"
    stroke="currentColor"
    stroke-linecap="round"
    stroke-linejoin="round"
    stroke-width="1.8"
    fill="none"
  >
    <path [attr.d]="paths[name]" />
  </svg>`,
})
export class Icon {
  @Input({ required: true }) name = "";
  paths = paths;
}
