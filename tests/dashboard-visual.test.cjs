"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "..");
const base = fs.readFileSync(path.join(root, "assets/forge-base.css"), "utf8");
const ui = fs.readFileSync(path.join(root, "assets/forge-ui.css"), "utf8");
const page = fs.readFileSync(path.join(root, "assets/dashboard.html"), "utf8");

test("dashboard header reuses the tab icon as decorative artwork", () => {
  assert.match(page, /rel="icon" type="image\/svg\+xml" href="\/assets\/favicon\.svg"/);
  assert.match(page, /<img class="brand-mark" src="\/assets\/favicon\.svg" width="38" height="38" alt="">/);
});

test("core navigation pairs every visible label with a distinct decorative vector", () => {
  const links = [...page.matchAll(/<a [^>]*data-view="([^"]+)"[^>]*>(.*?)<\/a>/g)];
  assert.ok(links.length >= 13);
  const marks = new Set();
  for (const [,view,body] of links) {
    const path = /<svg class="nav-icon" aria-hidden="true"[^>]*><path d="([^"]+)"\/><\/svg><span>[^<]+<\/span>/.exec(body);
    assert.ok(path && !marks.has(path[1]), view);
    marks.add(path[1]);
  }
});

function cssToken(css, name) {
  const match = css.match(new RegExp(`${name}:\\s*(#[0-9a-f]{6})`, "i"));
  assert.ok(match, `expected ${name} to be a six-digit hex token`);
  return match[1];
}

function luminance(hex) {
  const channels = hex.slice(1).match(/../g).map((value) => parseInt(value, 16) / 255)
    .map((value) => value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(first, second) {
  const [light, dark] = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}

test("dashboard keeps a light operator workspace with visible keyboard focus", () => {
  for (const token of [
    "--ss-canvas: #f3f5f7",
    "--ss-surface: #ffffff",
    "--ss-ink: #152333",
    "--ss-muted: #526274",
    "--ss-border: #d8e0e8",
    "--ss-primary: #146254",
    "--ss-focus: #146254",
  ]) assert.match(base, new RegExp(token));

  assert.match(base, /color-scheme:\s*light/);
  assert.match(base, /:focus-visible\s*\{[^}]*outline:\s*3px solid var\(--ss-focus\);[^}]*outline-offset:\s*3px/s);
  assert.match(ui, /@media \(max-width: 760px\)\s*\{[\s\S]*?body\.dashboard\s*\{\s*display:\s*block/);
  assert.match(page, /<nav id="forge-navigation" aria-label="Views">/);
  assert.match(page, /<button id="forge-navigation-toggle"[^>]*aria-controls="forge-navigation"[^>]*>Navigation<\/button>/);
});

test("sidebar keyboard focus has a light outline with at least 3:1 contrast", () => {
  const sidebarFocus = cssToken(base, "--ss-sidebar-focus");
  assert.equal(cssToken(base, "--ss-focus"), "#146254", "light canvas focus matches the primary action");
  assert.ok(
    contrastRatio(sidebarFocus, "#132131") >= 3,
    `sidebar focus ${sidebarFocus} must contrast at least 3:1 against #132131`,
  );
  assert.match(
    ui,
    /\.app-sidebar\s+:focus-visible\s*\{[^}]*outline-color:\s*var\(--ss-sidebar-focus\)/,
  );
  assert.match(
    ui,
    /@media\s*\(forced-colors:\s*active\)\s*\{[\s\S]*?\.app-sidebar\s+:focus-visible\s*\{[^}]*outline-color:\s*Highlight/,
  );
});

test("dashboard asset contract preserves local styles and responsive navigation", () => {
  assert.match(page, /<link rel="stylesheet" href="\/assets\/forge-base\.css">/);
  assert.match(page, /<link rel="stylesheet" href="\/assets\/forge-ui\.css">/);
  assert.doesNotMatch(page, /https?:\/\//);
  assert.match(ui, /\.app-sidebar\s*\{[\s\S]*?background:\s*#132131/);
  assert.match(ui, /\.connection-bar\s*\{[\s\S]*?border-radius:\s*16px/);
});
