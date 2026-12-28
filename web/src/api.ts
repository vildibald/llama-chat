/** An error answer of the server, with a code from `Failure` in auth.rs or `Problem` in chat.rs. */
export class ApiError extends Error {
  constructor(readonly code: string) {
    super(code);
  }
}

const texts: Record<string, string> = {
  unavailable: "This does not work right now. Try again later.",
  failed: "The single sign-on failed. Try again.",
  expired: "The login took too long. Try again.",
  "wrong-password": "The username or the password is wrong.",
  "too-many-attempts": "Too many failed logins. Try again in 15 minutes.",
  "no-role": "Your account has no access. Ask an admin for a role.",
  "name-taken":
    "llama-lb already has a user with your name and a password. Log in to llama-lb with that password and connect your account there.",
  "bad-name": "The name of your account cannot be used. Ask an admin.",
  disabled: "Your user is disabled. Ask an admin.",
  "key-disabled":
    "Your API key “llama-chat” is disabled in llama-lb. Enable it there, or ask an admin.",
  "not-found": "This does not exist any more.",
  "bad-request": "The server did not accept this input.",
  answering: "The model is still answering. Wait, or stop it first.",
  "model-not-found":
    "The model does not exist any more, or you may not use it. Choose another one.",
  "model-busy": "All models are busy. Try again shortly.",
  "model-failed": "The model could not answer.",
  "too-many-steps":
    "The model used its tools too often without an answer. Try again to let it go on.",
  stopped: "The answer was stopped.",
  "not-logged-in": "Your session has ended. Log in again.",
};

export function explain(error: unknown): string {
  const code = error instanceof ApiError ? error.code : "";
  return texts[code] ?? "Something went wrong. Try again.";
}

async function request(path: string, body?: unknown): Promise<Response> {
  const response = await fetch(
    path,
    body === undefined
      ? {}
      : {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            // Other sites cannot send this, see `guard` in auth.rs.
            "X-Requested-With": "llama-chat",
          },
          body: JSON.stringify(body),
        },
  );
  if (!response.ok) {
    const answer: unknown = await response.json().catch(() => null);
    const code =
      typeof answer === "object" && answer !== null && "error" in answer
        ? String(answer.error)
        : `HTTP ${response.status}`;
    throw new ApiError(code);
  }
  return response;
}

export interface Options {
  /** The text of the button for single sign-on. Without it, users log in with a password. */
  sso: string | null;
}

export interface User {
  username: string;
}

export async function getOptions(): Promise<Options> {
  return (await (await request("/auth/options")).json()) as Options;
}

/** The logged-in user, or null. */
export async function getUser(): Promise<User | null> {
  try {
    return (await (await request("/auth/me")).json()) as User;
  } catch (error) {
    if (error instanceof ApiError && error.code === "not-logged-in") {
      return null;
    }
    throw error;
  }
}

export async function getModels(): Promise<string[]> {
  const list = (await (await request("/api/models")).json()) as {
    data: { id: string }[];
  };
  return list.data.map((model) => model.id);
}

export async function login(username: string, password: string): Promise<void> {
  await request("/auth/login", { username, password });
}

export async function logout(): Promise<void> {
  await request("/auth/logout", {});
}
