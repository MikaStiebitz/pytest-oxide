// Landing page motion. The HTML already shows every final state; these timelines only
// replay how it got there, and nothing runs when the visitor prefers reduced motion.
import { gsap } from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { TextPlugin } from "gsap/TextPlugin";

gsap.registerPlugin(ScrollTrigger, TextPlugin);
// Lets the dev server be driven from the console; stripped from production builds.
if (import.meta.env.DEV) Object.assign(window, { gsap, ScrollTrigger });

const $ = <T extends Element = HTMLElement>(sel: string, root: ParentNode = document) => root.querySelector<T>(sel);
const $$ = <T extends Element = HTMLElement>(sel: string, root: ParentNode = document) => [
  ...root.querySelectorAll<T>(sel),
];

const ease = "expo.out";
// GSAP interpolates sRGB, so motion uses hex twins of the CSS tokens.
const color = { idle: "#c9c2c4", done: "#4ebe7d", rose: "#c72b76", wash: "#ffe7ef", line: "#c2bcbe", ink: "#1b1416" };
// Bars race at a fifth of the measured time.
const RACE_SCALE = 5;

function hero() {
  const term = $("[data-hero-term]");
  const race = $("[data-race]");
  if (!term || !race) return;

  const typed = $("[data-type]", term)!;
  const lines = $$("[data-line]", term);
  const fill = $("[data-fill]", term)!;
  const bars = $$("[data-race-bar]", race);
  const times = $$("[data-race-time]", race);
  const pyox = Number(bars.at(-1)!.dataset.seconds) / RACE_SCALE;

  const tl = gsap.timeline({ delay: 0.3 });
  tl.set(lines, { autoAlpha: 0 })
    .set(fill, { scaleX: 0 })
    .set(bars, { scaleX: 0 })
    .set(times, { autoAlpha: 0 })
    .fromTo(typed, { text: "" }, { text: "pyox", duration: 0.4, ease: "none" })
    .to(lines[0], { autoAlpha: 1, duration: 0.2 }, "+=0.15")
    .to(lines[1], { autoAlpha: 1, duration: 0.2 }, "<")
    .addLabel("go");

  // The terminal finishes together with the pyox bar.
  tl.to(fill, { scaleX: 1, duration: pyox, ease: "none" }, "go").to(lines[2], { autoAlpha: 1, duration: 0.25 });

  bars.forEach((bar, i) => {
    const duration = Number(bar.dataset.seconds) / RACE_SCALE;
    tl.to(bar, { scaleX: 1, duration, ease: "none" }, "go").to(
      times[i],
      { autoAlpha: 1, duration: 0.3 },
      `go+=${duration}`,
    );
  });
}

function verify() {
  const root = $("[data-verify]");
  const pre = root && $("pre", root);
  if (!pre) return;
  // Wrap each output line so it can arrive the way a terminal prints it.
  if (!$(".line", pre)) pre.innerHTML = pre.innerHTML
    .split("\n")
    .map((line) => `<span class="line">${line || " "}</span>`)
    .join("\n");
  const lines = $$(".line", pre);
  gsap.from(lines, {
    autoAlpha: 0,
    duration: 0.25,
    stagger: { each: 0.18, from: "start" },
    ease: "none",
    scrollTrigger: { trigger: root, start: "top 75%", once: true },
  });
}

function scheduler(pin: boolean) {
  const section = $("[data-scheduler]");
  const stage = section && $("[data-stage]", section);
  if (!section || !stage) return;

  const blocks = $$("[data-block]", stage);
  const finish = $("[data-finish]", stage)!;
  const sweep = $("[data-sweep]", stage)!;
  const steps = $$("[data-step]", section);
  const list = steps[0]?.parentElement;
  const width = () => stage.clientWidth;
  const laneHeight = () => stage.clientHeight / Number(getComputedStyle(stage).getPropertyValue("--lanes"));
  const num = (el: HTMLElement, key: string) => Number(el.dataset[key]);

  const setStep = (i: number) => {
    // Steps only sit next to the stage while it is pinned.
    if (!pin) return;
    list?.setAttribute("data-active", "");
    steps.forEach((s, j) => s.classList.toggle("active", j === i));
  };

  const tl = gsap.timeline({
    defaults: { ease: "power2.inOut" },
    scrollTrigger: pin
      ? {
          trigger: section,
          start: "top top",
          end: "+=180%",
          pin: true,
          scrub: 0.6,
          invalidateOnRefresh: true,
          onUpdate: (self) => setStep(self.progress < 0.3 ? 0 : self.progress < 0.62 ? 1 : 2),
        }
      : { trigger: stage, start: "top 70%", once: true, invalidateOnRefresh: true },
  });

  // 1. Files appear where a split by count would put them.
  tl.call(() => setStep(0))
    .fromTo(
      blocks,
      {
        x: (_i, el: HTMLElement) => (num(el, "nx") - num(el, "px")) * width(),
        y: (_i, el: HTMLElement) => (num(el, "nl") - num(el, "pl")) * laneHeight(),
        scaleX: 0,
        transformOrigin: "left center",
        backgroundColor: color.idle,
      },
      { scaleX: 1, duration: 1, stagger: { each: 0.025 }, ease },
    )
    .fromTo(
      finish,
      { x: () => (Number(finish.dataset.naive) - parseFloat(finish.style.getPropertyValue("--x"))) * width(), autoAlpha: 0 },
      { autoAlpha: 1, duration: 0.4 },
      "-=0.3",
    )
    .addLabel("pack", "+=0.3")
    .call(() => setStep(1), [], "pack");

  // 2. Longest first onto the least loaded worker: the finish line moves in.
  tl.to(blocks, { x: 0, y: 0, duration: 1.4, stagger: { each: 0.02, from: "end" } }, "pack").to(
    finish,
    { x: 0, duration: 1.4 },
    "pack+=0.3",
  );

  // 3. Every worker runs its own files and they finish together.
  tl.addLabel("run", "+=0.3").call(() => setStep(2), [], "run");
  const run = 1.6;
  tl.fromTo(
    sweep,
    { autoAlpha: 0, x: 0 },
    {
      autoAlpha: 1,
      x: () => parseFloat(finish.style.getPropertyValue("--x")) * width(),
      duration: run,
      ease: "none",
    },
    "run",
  );
  blocks.forEach((block) => {
    tl.to(block, { backgroundColor: color.done, duration: 0.15, ease: "none" }, `run+=${num(block, "end") * run}`);
  });
  tl.to(sweep, { autoAlpha: 0, duration: 0.3 });
}

function importGraph() {
  const root = $("[data-graph]");
  const svg = root && $("svg", root);
  if (!svg) return;

  const depth = Math.max(...$$<SVGElement>("[data-edge-step]", svg).map((e) => Number(e.dataset.edgeStep)));
  const tl = gsap.timeline({ scrollTrigger: { trigger: svg, start: "top 70%", once: true } });

  tl.set($$<SVGElement>(".edge.hot", svg), { stroke: color.idle, strokeWidth: 1.5 })
    .set($$<SVGElement>(".node.cold", svg), { opacity: 1 })
    .set($$<SVGElement>(".node.hit rect", svg), { fill: "#fff", stroke: color.line })
    .from($$<SVGElement>(".node.changed rect", svg), { fill: "#fff", stroke: color.line, duration: 0.5 })
    .from($$<SVGElement>(".node.changed text", svg), { fill: color.ink, duration: 0.5 }, "<");

  for (let step = 1; step <= depth; step++) {
    const edges = $$<SVGElement>(`[data-edge-step="${step}"]`, svg);
    const nodes = $$<SVGElement>(`[data-node-step="${step}"] rect`, svg);
    tl.fromTo(
      edges,
      { strokeDasharray: 1, strokeDashoffset: 1, stroke: color.rose, strokeWidth: 2 },
      { strokeDashoffset: 0, duration: 0.7, ease: "power2.inOut", stagger: 0.08 },
    ).to(nodes, { fill: color.wash, stroke: color.rose, duration: 0.35, stagger: 0.06 }, "-=0.15");
  }
  tl.to($$<SVGElement>(".node.cold", svg), { opacity: 0.5, duration: 0.5 }, "+=0.1");
}

function benchmarks() {
  const root = $("[data-bench]");
  if (!root) return;
  for (const group of $$(".bench-group", root)) {
    gsap.from($$("[data-bench-bar]", group), {
      scaleX: 0,
      duration: 1.1,
      ease,
      stagger: 0.08,
      scrollTrigger: { trigger: group, start: "top 80%", once: true },
    });
  }
}

const mm = gsap.matchMedia();
mm.add("(prefers-reduced-motion: no-preference)", () => {
  hero();
  verify();
  importGraph();
  benchmarks();
});
// The scheduler pins on large screens and plays once on small ones; it rebuilds when that flips.
mm.add({ wide: "(min-width: 60rem) and (min-height: 46rem)", narrow: "not ((min-width: 60rem) and (min-height: 46rem))", motion: "(prefers-reduced-motion: no-preference)" }, (context) => {
  const { wide, motion } = context.conditions as { wide: boolean; motion: boolean };
  if (motion) scheduler(wide);
});

// Fonts change line heights, which moves every trigger.
document.fonts?.ready.then(() => ScrollTrigger.refresh());
