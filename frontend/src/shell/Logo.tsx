export function Logo({ size = 28 }: { size?: number }) {
  return (
    <span
      aria-hidden="true"
      className="inline-flex items-center justify-center rounded-lg bg-teal-600 font-semibold text-white"
      style={{ width: size, height: size, fontSize: size * 0.55 }}
    >
      B
    </span>
  );
}
