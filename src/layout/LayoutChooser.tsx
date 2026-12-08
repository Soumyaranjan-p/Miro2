import { useState } from "react";
import { Terminal } from "lucide-react";

import "./LayoutChooser.css";

type OptionId = "opt1" | "opt2" | "opt3" | "opt4";
type LayoutId = "a" | "b" | "c" | "d" | "e" | "f" | "g" | "h";

const TERM = <Terminal size={12} className="lc-term-icon" strokeWidth={1.8} />;
const TERM_LG = <Terminal size={16} className="lc-term-icon" strokeWidth={1.8} />;

function Pane({ children }: { children?: React.ReactNode }) {
  return <div className="lc-pane">{children ?? TERM_LG}</div>;
}

function OptionCard({
  id,
  selected,
  onSelect,
  children,
}: {
  id: OptionId;
  selected: boolean;
  onSelect: (id: OptionId) => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className="lc-opt"
      data-selected={selected ? "true" : undefined}
      aria-pressed={selected}
      aria-label={`Layout option ${id}`}
      onClick={() => onSelect(id)}
    >
      {children}
    </button>
  );
}

function Thumb({
  id,
  selected,
  onSelect,
  children,
}: {
  id: LayoutId;
  selected: boolean;
  onSelect: (id: LayoutId) => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className="lc-thumb"
      data-selected={selected ? "true" : undefined}
      aria-pressed={selected}
      aria-label={`Layout ${id}`}
      onClick={() => onSelect(id)}
    >
      <div className="lc-thumb-inner">{children}</div>
    </button>
  );
}

// --- Option bars ---

function Bar1() {
  return (
    <div className="lc-bar">
      <div className="lc-slot lc-slot--blue" style={{ flex: 1 }}>{TERM}</div>
      <div className="lc-slot" style={{ flex: 1 }} />
      <div className="lc-slot" style={{ flex: 1 }} />
    </div>
  );
}

function Bar2() {
  return (
    <div className="lc-bar">
      <div className="lc-slot lc-slot--blue" style={{ flex: 1 }}>{TERM}</div>
      <div className="lc-slot" style={{ flex: 1 }} />
    </div>
  );
}

function Bar3() {
  return (
    <div className="lc-bar lc-bar--grid">
      <div className="lc-slot lc-slot--blue" style={{ gridColumn: "span 2" }}>{TERM}</div>
      <div className="lc-slot" />
    </div>
  );
}

function Bar4() {
  return (
    <div className="lc-bar">
      <div className="lc-slot lc-slot--blue" style={{ flex: 1, borderRadius: 6 }}>{TERM}</div>
    </div>
  );
}

const OPTION_BARS = {
  opt1: Bar1,
  opt2: Bar2,
  opt3: Bar3,
  opt4: Bar4,
};

// --- Thumbnail inners ---

function Row({ children }: { children: React.ReactNode }) {
  return (
    <div style={{ flex: 1, display: "flex", gap: 2, background: "#3a3a3a", borderRadius: 6, overflow: "hidden" }}>
      {children}
    </div>
  );
}

const ThumbA = () => (
  <Row>
    <Pane>{TERM_LG}</Pane>
  </Row>
);
const ThumbB = () => (
  <Row>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
  </Row>
);
const ThumbC = () => (
  <Row>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
  </Row>
);
const ThumbD = () => (
  <Row>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
  </Row>
);
const ThumbE = () => (
  <div style={{ flex: 1, display: "grid", gridTemplateColumns: "1fr 1fr", gap: 2, background: "#3a3a3a", borderRadius: 6, overflow: "hidden" }}>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
  </div>
);
const ThumbF = () => (
  <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 2, background: "#3a3a3a", borderRadius: 6, overflow: "hidden" }}>
    <div style={{ flex: 1, display: "flex", gap: 2 }}>
      <Pane>{TERM_LG}</Pane>
      <Pane>{TERM_LG}</Pane>
    </div>
    <Pane>{TERM_LG}</Pane>
  </div>
);
const ThumbG = () => (
  <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 2, background: "#3a3a3a", borderRadius: 6, overflow: "hidden" }}>
    <div style={{ flex: 1, display: "flex", gap: 2 }}>
      <Pane>{TERM_LG}</Pane>
      <Pane>{TERM_LG}</Pane>
      <Pane>{TERM_LG}</Pane>
    </div>
    <Pane>{TERM_LG}</Pane>
  </div>
);
const ThumbH = () => (
  <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 2, background: "#3a3a3a", borderRadius: 6, overflow: "hidden" }}>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
    <Pane>{TERM_LG}</Pane>
  </div>
);

const TOP_ROW: LayoutId[] = ["a", "b", "c", "d"];
const BOTTOM_ROW: LayoutId[] = ["e", "f", "g", "h"];

const THUMB_INNER = {
  a: ThumbA,
  b: ThumbB,
  c: ThumbC,
  d: ThumbD,
  e: ThumbE,
  f: ThumbF,
  g: ThumbG,
  h: ThumbH,
};

export function LayoutChooser() {
  const [selectedOption, setSelectedOption] = useState<OptionId>("opt1");
  const [selectedTop, setSelectedTop] = useState<LayoutId>("b");
  const [selectedBottom, setSelectedBottom] = useState<LayoutId>("e");

  const handleTop = (id: LayoutId) => setSelectedTop(id);
  const handleBottom = (id: LayoutId) => setSelectedBottom(id);

  return (
    <div className="lc-root">
      <div style={{ width: "100%", maxWidth: 1280, marginBottom: 24 }}>
        <h1 className="lc-emoji-title" aria-label="Choose your layout">🤖🎵🎨📱</h1>
      </div>
      <div className="lc-sections">
        {/* Left column */}
        <div className="lc-col lc-col--left">
          <h2 className="lc-title">LAYOUT OPTIONS</h2>
          <div className="lc-opts">
            {(["opt1", "opt2", "opt3", "opt4"] as OptionId[]).map((id) => {
              const Bar = OPTION_BARS[id];
              return (
                <OptionCard
                  key={id}
                  id={id}
                  selected={selectedOption === id}
                  onSelect={setSelectedOption}
                >
                  <Bar />
                </OptionCard>
              );
            })}
          </div>
        </div>

        {/* Right section */}
        <div className="lc-col lc-col--right">
          <h2 className="lc-title">LAYOUTS</h2>
          <div className="lc-grid">
            {TOP_ROW.map((id) => {
              const Inner = THUMB_INNER[id];
              return (
                <Thumb
                  key={id}
                  id={id}
                  selected={selectedTop === id}
                  onSelect={handleTop}
                >
                  <Inner />
                </Thumb>
              );
            })}
            {BOTTOM_ROW.map((id) => {
              const Inner = THUMB_INNER[id];
              return (
                <Thumb
                  key={id}
                  id={id}
                  selected={selectedBottom === id}
                  onSelect={handleBottom}
                >
                  <Inner />
                </Thumb>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}

export default LayoutChooser;