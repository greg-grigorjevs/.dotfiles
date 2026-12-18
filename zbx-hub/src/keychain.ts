const tokenCache = new Map<string, string>();

export interface TokenLookup {
  readonly envVar: string;
  readonly service: string;
  readonly account: string;
}

export async function readSecretToken(lookup: TokenLookup): Promise<string> {
  const fromEnv = process.env[lookup.envVar]?.trim();
  if (fromEnv) return fromEnv;

  const cacheKey = `${lookup.service}:${lookup.account}`;
  const cached = tokenCache.get(cacheKey);
  if (cached) return cached;

  const proc = Bun.spawn(
    [
      "/usr/bin/security",
      "find-generic-password",
      "-s",
      lookup.service,
      "-a",
      lookup.account,
      "-w",
    ],
    {
      stdout: "pipe",
      stderr: "pipe",
    },
  );

  const [exitCode, stdout] = await Promise.all([
    proc.exited,
    new Response(proc.stdout).text(),
  ]);

  if (exitCode !== 0) {
    throw new Error(
      `Missing Keychain secret for service '${lookup.service}' (account '${lookup.account}')`,
    );
  }

  const token = stdout.trim();
  if (!token) {
    throw new Error(`Empty Keychain secret for service '${lookup.service}'`);
  }

  tokenCache.set(cacheKey, token);
  return token;
}
