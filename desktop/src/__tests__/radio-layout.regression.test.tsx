import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RadioPanel } from "../components/RadioPanel";
import { useEngineerStore } from "../state/useEngineerStore";
import type { RadioMessage } from "../types/engineer";

function makeMessage(id: string, text: string): RadioMessage {
  return {
    id,
    timestamp_ms: 1700000000000,
    category: "ENGINEER_REPLY",
    intent_type: "FUEL_STATUS",
    text,
    origin: "SYSTEM",
  };
}

function resetStore(): void {
  useEngineerStore.setState({
    backendOnline: false,
    isSettingsOpen: false,
    lastError: null,
    settings: null,
    snapshot: null,
    connectionState: "DISCONNECTED",
    simulatorSource: "assetto_corsa",
    capabilities: null,
    telemetry: null,
    pitStop: null,
    voice: null,
    radioLog: [],
    availableCompounds: [],
    compoundsSource: "UNAVAILABLE",
  });
}

describe("RadioPanel 1280x720 layout & scroll containment regressions", () => {
  const originalScrollIntoView = Element.prototype.scrollIntoView;

  beforeEach(() => {
    resetStore();
  });

  afterEach(() => {
    Element.prototype.scrollIntoView = originalScrollIntoView;
    vi.restoreAllMocks();
  });

  it("scrolls only the internal feed container instead of calling scrollIntoView (which scrolls the parent column and clips PitStopPanel at 1280x720)", () => {
    const scrollIntoViewSpy = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoViewSpy;

    const { container } = render(
      <div className="lg:overflow-y-auto">
        <RadioPanel />
      </div>,
    );

    // Must not call scrollIntoView on mount (previously scrolled right column by 15px on cold boot)
    expect(scrollIntoViewSpy).not.toHaveBeenCalled();

    const feed = container.querySelector('[data-testid="radio-panel"] div.overflow-y-auto') as HTMLDivElement;
    expect(feed).not.toBeNull();

    // Simulate scrollable feed where user is at bottom
    Object.defineProperty(feed, "scrollHeight", { configurable: true, value: 420 });
    Object.defineProperty(feed, "clientHeight", { configurable: true, value: 180 });
    feed.scrollTop = 240;

    act(() => {
      useEngineerStore.setState({
        radioLog: [makeMessage("m1", "Autonomía segura de 6.2 vueltas.")],
      });
    });

    // Must scroll the internal feed container directly without scrolling ancestor columns
    expect(scrollIntoViewSpy).not.toHaveBeenCalled();
    expect(feed.scrollTop).toBe(420);

    // When user scrolls up to read history, incoming messages must not hijack scrollTop
    feed.scrollTop = 20;
    fireEvent.scroll(feed);

    act(() => {
      useEngineerStore.setState({
        radioLog: [
          makeMessage("m1", "Autonomía segura de 6.2 vueltas."),
          makeMessage("m2", "Ventana de pit abierta."),
        ],
      });
    });

    expect(scrollIntoViewSpy).not.toHaveBeenCalled();
    expect(feed.scrollTop).toBe(20);
  });

  it("does not pair lg:min-h-[160px] panel height with a min-h-[100px] feed that overflows the card at 1280x720", () => {
    render(<RadioPanel />);

    const panel = screen.getByTestId("radio-panel");
    const feed = panel.querySelector("div.overflow-y-auto") as HTMLElement;
    expect(feed).not.toBeNull();

    // At 1280x720, header + quick prompts + input form + paddings require ~151px before the feed.
    // Pairing lg:min-h-[160px] with feed min-h-[100px] forces 251px of children out of the 160px card.
    const hasIncompatibleMinHeights =
      panel.className.includes("lg:min-h-[160px]") && feed.className.includes("min-h-[100px]");
    expect(hasIncompatibleMinHeights).toBe(false);
  });
});
