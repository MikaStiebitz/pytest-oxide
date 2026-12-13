import { defineConfig } from "astro/config";

export default defineConfig({
  site: process.env.PUBLIC_SITE_URL,
  trailingSlash: "never",
  markdown: {
    shikiConfig: { theme: "css-variables" },
  },
});
