// Loads the Google Maps JavaScript API on demand (#102). Nothing calls this
// unless the organization chose Google and connected a key, so with the map off
// the browser never contacts Google.

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Google = any;

let loading: Promise<Google> | undefined;

export function loadGoogleMaps(key: string): Promise<Google> {
  const w = window as unknown as { google?: { maps?: unknown }; __bosMapsReady?: () => void };
  if (w.google?.maps) return Promise.resolve(w.google);
  loading ??= new Promise((resolve, reject) => {
    w.__bosMapsReady = () => resolve(w.google);
    const s = document.createElement("script");
    s.src = `https://maps.googleapis.com/maps/api/js?key=${encodeURIComponent(key)}&libraries=places&loading=async&callback=__bosMapsReady`;
    s.async = true;
    s.onerror = () => {
      loading = undefined;
      reject(new Error("The Google map couldn't load. Check the key on the Integrations page."));
    };
    document.head.appendChild(s);
  });
  return loading;
}

/** A place picked from the Google search: where it is and what Google calls it. */
export type Found = { at: { lat: number; lng: number }; name: string; address: string };
/** One line in our own suggestion list. */
export type Suggestion = { id: string; main: string; secondary: string; pick: () => Promise<Found | undefined> };

/**
 * Search with Places API (New) (#531). The legacy `places.Autocomplete` widget
 * isn't available to Google projects made after March 2025, so we ask for
 * suggestions ourselves and draw the list. One session token covers the typing
 * and the single details call, so a search bills as one session; the fields
 * stay name, address and location.
 */
export function placesSearch(g: Google) {
  const places = g.maps.places;
  let token = new places.AutocompleteSessionToken();
  return {
    async suggest(input: string): Promise<Suggestion[]> {
      const { suggestions } = await places.AutocompleteSuggestion.fetchAutocompleteSuggestions({ input, sessionToken: token, includedRegionCodes: ["us"] });
      return (suggestions as Google[])
        .map((s) => s.placePrediction)
        .filter(Boolean)
        .slice(0, 5)
        .map((p: Google, i: number) => ({
          id: String(p.placeId ?? i),
          main: String(p.mainText ?? p.text ?? ""),
          secondary: String(p.secondaryText ?? ""),
          pick: async () => {
            const place = p.toPlace();
            await place.fetchFields({ fields: ["displayName", "formattedAddress", "location"] });
            token = new places.AutocompleteSessionToken();
            const loc = place.location;
            if (!loc) return undefined;
            return { at: { lat: loc.lat(), lng: loc.lng() }, name: place.displayName ?? "", address: place.formattedAddress ?? "" };
          },
        }));
    },
  };
}
