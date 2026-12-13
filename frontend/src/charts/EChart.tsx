// The one chart component for the app (design doc: one chart library, Apache
// ECharts). ECharts loads only on screens that draw a chart, as its own chunk,
// and renders SVG so charts stay sharp and print well. Every chart carries a
// plain sentence as its accessible name.
import { useEffect, useRef } from "react";
import type { EChartsCoreOption } from "echarts/core";

type Echarts = typeof import("echarts/core");
let loading: Promise<Echarts> | undefined;

/** Loads ECharts with the pieces the app uses, once. */
export function loadEcharts(): Promise<Echarts> {
  loading ??= (async () => {
    const [core, charts, components, renderers] = await Promise.all([
      import("echarts/core"),
      import("echarts/charts"),
      import("echarts/components"),
      import("echarts/renderers"),
    ]);
    core.use([
      charts.LineChart,
      charts.BarChart,
      components.GridComponent,
      components.TooltipComponent,
      components.LegendComponent,
      components.MarkAreaComponent,
      renderers.SVGRenderer,
    ]);
    return core;
  })();
  return loading;
}

export function EChart({ option, label, height = 260 }: { option: EChartsCoreOption; label: string; height?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let disposed = false;
    let chart: ReturnType<Echarts["init"]> | undefined;
    const onResize = () => chart?.resize();
    loadEcharts()
      .then((ec) => {
        if (disposed || !ref.current) return;
        chart = ec.init(ref.current, undefined, { renderer: "svg" });
        chart.setOption(option);
        window.addEventListener("resize", onResize);
      })
      .catch(() => {
        // The sentence above every chart still says what it shows.
      });
    return () => {
      disposed = true;
      window.removeEventListener("resize", onResize);
      chart?.dispose();
    };
  }, [option]);
  return <div ref={ref} role="img" aria-label={label} style={{ width: "100%", height }} />;
}
