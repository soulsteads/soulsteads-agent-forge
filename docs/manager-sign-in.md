# Use Agent Manager for the Forge dashboard

This option requires coordinated source builds of this product and Agent Manager. For an unmanaged installation, leave the profile and marker absent, leave `SOULSTEADS_FORGE_HTTPS_ORIGIN` unset, and follow the normal sign-in instructions.

## Enable managed sign-in

1. Provision the local identities and roles before switching. Set `SOULSTEADS_FORGE_HTTPS_ORIGIN` to the dashboard origin. Start the configured web service without browser owner enrollment. Map each subject to an existing actor from `config.json`. The actor retains its workflow ownership, capabilities and type restrictions. Keep bearer tokens, MCP access and hooks private for automation.
2. Follow `docs/managed-products.md` in the Agent Manager source tree. Use a dedicated HTTPS hostname and a private backend. Register the exact callback at `/auth/manager/callback` and grant **Member** on the corresponding application in Manager. Keep each application's browser cookies and client secret separate.
3. Stop the service and put the private `manager-auth.json` profile in the Forge home selected by `--home` or `FORGE_HOME`. Set file permissions to 0600 and use the account that runs the service. Set the profile's issuer to the Manager audience and map immutable Manager account IDs to the exact local names. Restart the service.
4. Open `/` on the product hostname and choose **Sign in with Agent Manager**. Check the destination before approving. Verify both permitted and denied actions. Sign out of Manager and confirm that the next protected request loses access.

## Use named application roles

For named roles, follow `docs/managed-authorization.md` in Agent Manager. Deploy the role-aware Forge client before enabling this application's role catalog in Manager. In the private profile, map the immutable Manager subject and the exact assigned `role` to an existing Forge actor using its `account` name. Keep each actor mapping unique. For applications without a role catalog, omit `role` and retain subject-only mappings. Forge still enforces each actor's existing permissions. After changing a named grant, sign in again and verify permitted and denied actions.

## Operate and recover

The product keeps a `manager-auth.required` marker in the same directory. Preserve it when rotating the secret. If the profile is missing or Manager cannot validate a session, restore the profile or connection. A managed outage must not switch the installation back to local login.

To return to unmanaged operation, stop the service, revoke its application grants and remove the registration in Manager. Validate local recovery access and invalidate prior sessions. Remove both private profile and marker under host administration, unset `SOULSTEADS_FORGE_HTTPS_ORIGIN`, restore local login settings and verify locally before enabling access.
