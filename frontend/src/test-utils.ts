import { screen, waitFor } from "@testing-library/react";

/**
 * The button with this name once it can be pressed. A save that is still
 * finishing keeps a button hidden or disabled for a moment, and a click on a
 * disabled button does nothing, so on a busy CI machine a plain `getByRole`
 * then `click` can be lost (#603).
 */
export async function pressable(name: string | RegExp): Promise<HTMLElement> {
  const b = await screen.findByRole("button", { name });
  await waitFor(() => expect(b).toBeEnabled());
  return b;
}
