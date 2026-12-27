import { useState, type FormEvent } from "react";
import { Lock, TriangleAlert } from "lucide-react";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { errorMessage, signIn } from "@/lib/api";

/** Asked for before a browser sees anything, when the server has a password. */
export function LoginView({ onSignedIn }: { onSignedIn: () => void }) {
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!password || busy) return;
    setBusy(true);
    setError(null);
    try {
      await signIn(password);
      onSignedIn();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex h-full items-center justify-center p-6">
      <form className="w-full max-w-sm" onSubmit={(e) => void submit(e)}>
        <Card className="gap-4 py-5">
          <CardHeader className="gap-1 px-5">
            <CardTitle className="flex items-center gap-2 text-base">
              <span className="size-2 rounded-full bg-primary" />
              Sign in to kitout
            </CardTitle>
            <CardDescription className="text-xs">
              This kitout web UI is protected by a password.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-3 px-5">
            <Input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="Password"
              autoComplete="current-password"
              autoFocus
              className="h-10 text-base sm:h-9 sm:text-xs"
            />
            {error && (
              <Alert variant="destructive">
                <TriangleAlert className="size-4" />
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}
            <Button type="submit" className="w-full" disabled={!password || busy}>
              <Lock className="size-3.5" />
              {busy ? "Signing in…" : "Sign in"}
            </Button>
          </CardContent>
        </Card>
      </form>
    </div>
  );
}
