import { Lock, TriangleAlert } from "lucide-solid";
import { createSignal, Show } from "solid-js";
import { Alert, AlertDescription } from "../components/ui/alert";
import { Button } from "../components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../components/ui/card";
import { Input } from "../components/ui/input";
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
          <CardHeader>
            <CardTitle>Sign in</CardTitle>
            <CardDescription>This loadout web UI has a password.</CardDescription>
          </CardHeader>
          <CardContent class="space-y-3">
            <Input
              type="password"
              value={password()}
              onInput={(e) => setPassword(e.currentTarget.value)}
              placeholder="Password"
              autocomplete="current-password"
              autofocus
              class="max-sm:h-10 max-sm:text-base"
            />
            <Show when={error()}>
              <Alert variant="destructive" class="selectable">
                <TriangleAlert />
                <AlertDescription>{error()}</AlertDescription>
              </Alert>
            </Show>
            <Button type="submit" class="w-full" disabled={!password() || busy()}>
              <Lock /> {busy() ? "Signing in…" : "Sign in"}
            </Button>
          </CardContent>
        </Card>
      </form>
    </div>
  );
}
