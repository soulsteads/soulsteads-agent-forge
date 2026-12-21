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
    assert.match(body, /focusable="false"/);
    marks.add(path[1]);
  }
});

test("overview tables can wrap when extension navigation is present at phone width", () => {
  assert.match(ui, /@media \(max-width: 380px\) \{[\s\S]*?#view-overview \.card table \{ overflow-wrap: anywhere; \}/);
  assert.match(ui, /#x-body > h2 \{ overflow-wrap: anywhere; \}/);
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
    "--ss-canvas: #f5f7fb",
    "--ss-surface: #ffffff",
    "--ss-ink: #14213a",
    "--ss-muted: #4c5c75",
    "--ss-border: #dbe4f0",
    "--ss-primary: #4338ca",
    "--ss-focus: #4338ca",
  ]) assert.match(base, new RegExp(token));

  assert.match(base, /color-scheme:\s*light/);
  assert.match(base, /:focus-visible\s*\{[^}]*outline:\s*3px solid var\(--ss-focus\);[^}]*outline-offset:\s*3px/s);
  assert.match(ui, /@media \(max-width: 760px\)\s*\{[\s\S]*?body\.dashboard\s*\{\s*display:\s*block/);
  assert.match(page, /<nav id="forge-navigation" aria-label="Views">/);
  assert.match(page, /<button id="forge-navigation-toggle"[^>]*aria-controls="forge-navigation"[^>]*>Navigation<\/button>/);
});

test("sidebar keyboard focus has a light outline with at least 3:1 contrast", () => {
  const sidebarFocus = cssToken(base, "--ss-sidebar-focus");
  assert.equal(cssToken(base, "--ss-focus"), "#4338ca", "light canvas focus remains indigo");
  assert.ok(
    contrastRatio(sidebarFocus, "#14213a") >= 3,
    `sidebar focus ${sidebarFocus} must contrast at least 3:1 against #14213a`,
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
  const helpLink = 'href="https://github.com/soulsteads/soulsteads-agent-forge#quick-start"';
  const docsLink = 'href="https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/guide.md"';
  assert.doesNotMatch(page.replace(helpLink, "").replace(docsLink, ""), /https?:\/\//);
  const navigation = /<nav id="forge-navigation"[^>]*>([\s\S]*?)<\/nav>/.exec(page)[1];
  assert.ok(navigation.includes(
    `${docsLink} target="_blank" rel="noopener noreferrer" aria-label="Documentation (opens in a new tab)"`,
  ));
  assert.match(ui, /\.app-sidebar\s*\{[\s\S]*?background:\s*#14213a/);
  assert.match(ui, /\.connection-bar\s*\{[\s\S]*?border-radius:\s*16px/);
});

test("the disconnected console describes how to find the token without changing the input", () => {
  assert.match(page, /<input id="token" type="password" autocomplete="off" required aria-describedby="token-help">/);
  assert.match(page, /<summary>Where do I find my token\?<\/summary>/);
  assert.match(page, /<code>actors\.operator\.token<\/code> in its private <code>config\.json<\/code>/);
  assert.match(page, /href="https:\/\/github\.com\/soulsteads\/soulsteads-agent-forge#quick-start" target="_blank" rel="noopener noreferrer"/);
});
