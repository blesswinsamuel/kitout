import { Lock } from "lucide-solid";
import { createSignal, Show } from "solid-js";
import { Button } from "../components/ui/button";
import { Card, CardHeader } from "../components/ui/card";
import { errorMessage, signIn } from "../lib/api";

/** Asked for before a browser sees anything, when the server has a password. */
export function LoginView(props: { onSignedIn: () => void }) {
  const [password, setPassword] = createSignal("");
  const [error, setError] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(false);

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    if (!password() || busy()) return;
    setBusy(true);
    setError(null);
    try {
      await signIn(password());
      props.onSignedIn();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div class="flex h-full items-center justify-center p-6">
      <form class="w-full max-w-sm" onSubmit={(e) => void submit(e)}>
        <Card>
          <CardHeader title="Sign in" description="This loadout web UI has a password." />
          <div class="space-y-3 p-4">
            <input
              type="password"
              value={password()}
              onInput={(e) => setPassword(e.currentTarget.value)}
              placeholder="Password"
              autocomplete="current-password"
              autofocus
              class="h-7 w-full rounded-md border bg-background px-2 text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-10 max-sm:text-base"
            />
            <Show when={error()}>
              <div class="selectable rounded-md border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
                {error()}
              </div>
            </Show>
            <Button type="submit" class="w-full" disabled={!password() || busy()}>
              <Lock /> {busy() ? "Signing in…" : "Sign in"}
            </Button>
          </div>
        </Card>
      </form>
    </div>
  );
}
