export const repo: string = import.meta.env.PUBLIC_REPO_URL || "https://github.com/MikaStiebitz/pytest-oxide";

export const install = [
  { label: "uv", command: "uv tool install pytest-oxide" },
  { label: "pip", command: "pip install pytest-oxide" },
  { label: "cargo", command: "cargo install pytest-oxide" },
];
