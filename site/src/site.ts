// Set PUBLIC_REPO_URL (e.g. in Vercel) once the repository is public; GitHub links stay hidden until then.
export const repo: string | undefined = import.meta.env.PUBLIC_REPO_URL || undefined;

export const install = [
  { label: "uv", command: "uv tool install pytest-oxide" },
  { label: "pip", command: "pip install pytest-oxide" },
  { label: "cargo", command: "cargo install pytest-oxide" },
];
