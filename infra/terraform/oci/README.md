# Hotel App on OCI Always Free

This Terraform slice creates a development deployment on one Oracle Cloud Infrastructure Ampere A1 Flex VM. Cloud-init installs Docker, checks out this repository, reads runtime secrets through an instance principal, and starts `deploy/docker-compose.prod.yml`.

It is deliberately a development design. It does not use OCI Database because OCI Always Free does not provide a managed PostgreSQL service suitable for this stack. PostgreSQL therefore runs in Docker on the VM alongside the backend and frontend.

## What it creates

- One VCN, internet gateway, public route table, public subnet, and application security list.
- One `VM.Standard.A1.Flex` instance using a region-compatible ARM64 Ubuntu 24.04 image, with PV in-transit encryption (`is_pv_encryption_in_transit_enabled = true`) on boot/data volumes and legacy IMDSv1 disabled (`are_legacy_imds_endpoints_disabled = true`).
- An ephemeral public IP by default, or an optional regional reserved public IP.
- A boot volume and an optional paravirtualized block volume.
- A dynamic group and compartment policy that let only this instance read the two named OCI Vault secret bundles.
- Cloud-init bootstrap scripts (`sshd` + `ufw` hardening, Docker, local `:bootstrap` builds) and a systemd service for the Docker Compose stack.

By default, all external ingress is closed (`ssh_ingress_cidrs = []`, `web_ingress_cidrs = []`, `expose_backend_port = false`): ports `80`/`443` stay closed until `web_ingress_cidrs` is populated, port `3030` stays closed unless `expose_backend_port = true`, and `ssh_ingress_cidrs` rejects `0.0.0.0/0` and `::/0` (requiring IPv4 `/24+` or IPv6 `/64+` CIDRs). `ufw` on the VM defaults to deny incoming and allows only `22/tcp`, `80/tcp`, and `443/tcp`. PostgreSQL port `5432` is not allowed through the OCI security list.

The Compose deployment mounts host paths under `/opt/saliminn`, expects release env/secrets configuration, and keeps proxy-header trust disabled unless explicitly enabled.

## Layout

```text
infra/terraform/oci/
  backend.dev.hcl.example
  modules/
    instance/
    network/
  templates/
    bootstrap.sh.tftpl
  environments/
    dev/
```

## Always Free caveats

Always Free eligibility and capacity are account-, region-, and availability-domain-dependent. The commonly advertised tenancy allowance is up to four Ampere A1 OCPUs, 24 GB of A1 memory, and 200 GB total boot/block volume capacity, but Oracle can change service limits and available shapes. Confirm the current limits and the console's Always Free eligibility before applying.

An eligible limit is not a capacity reservation. A1 launches frequently fail with an out-of-host-capacity response in busy availability domains. Try another availability domain or region rather than changing the stack to a paid shape unintentionally. Terraform cannot guarantee capacity and this repository does not retry paid alternatives.

The defaults request two OCPUs, 12 GB memory, and a 50 GB boot volume. The module rejects allocations above the common A1 and 200 GB storage ceilings, but those checks do not prove that the tenancy has unused free quota. A reserved public IP and Object Storage state bucket also consume tenancy resources; verify their current pricing and free eligibility.

There is no SLA, horizontal redundancy, managed database failover, or automatic VM replacement in this slice. Treat all data as disposable unless backups have been tested.

## PostgreSQL 19 Beta boundary

The Compose stack (`deploy/docker-compose.prod.yml`) currently uses `postgres:19beta3`. This infrastructure preserves that choice only for development. Do not promote the VM or its database volume to production, and do not assume an in-place upgrade path from a beta database cluster.

PostgreSQL's entrypoint applies the V1 baseline and `seed.sql` once, when it initializes a new empty volume. Note that `deploy/docker-compose.prod.yml` does not run a separate patch-runner container; during first boot `templates/bootstrap.sh.tftpl` automatically initializes `/opt/saliminn/initdb`, starts `postgres`, runs `apply-patches.sh`, and provisions the least-privilege `hotel_app` runtime role (`deploy/db-least-privilege.sql`) before starting the backend and frontend. After subsequent manual `git pull` updates, run `apply-patches.sh` before restarting the backend (the backend refuses to start on a database missing a revision).

## Prerequisites

- Terraform 1.5.7 or a newer Terraform 1.x release.
- OCI API-key authentication configured through environment variables or the optional provider metadata variables.
- A compartment where the Terraform principal can manage networking, instances, volumes, dynamic groups, and policies.
- Two existing OCI Vault secrets in the target compartment:
  - `postgres_password_secret_ocid`: one non-empty, single-line PostgreSQL password.
  - `jwt_secret_ocid`: one single-line random value of at least 32 characters.
- At least one SSH public key.
- Network egress from the VM to Ubuntu, Docker, Python, GitHub, and OCI endpoints during bootstrap.

Secret OCIDs are identifiers, not secret values. Terraform stores the OCIDs and rendered cloud-init in state, but it never reads or stores either secret value. Do not put secrets in `terraform.tfvars`, `pre_compose_script`, `post_compose_script`, Git URLs, or Terraform backend files.

The instance-principal policy is created only after the instance exists, so cloud-init retries Vault access while OCI identity policy changes propagate. Bootstrap can consequently take tens of minutes, especially while building the Rust backend on A1.

## Remote state in OCI Object Storage

Terraform 1.5.7 can use OCI Object Storage through its S3 compatibility endpoint. Local state is the default. To opt into remote state, create a private, versioned bucket separately, copy `environments/dev/backend.s3.tf.example` to `environments/dev/backend.tf`, copy `backend.dev.hcl.example` to `backend.dev.hcl`, and replace the bucket, namespace, endpoint, and region placeholders.

Create an OCI Customer Secret Key for a narrowly scoped state user and expose it only to the Terraform process:

```bash
export AWS_ACCESS_KEY_ID='customer-secret-key-access-key'
export AWS_SECRET_ACCESS_KEY='customer-secret-key-secret'
```

Do not commit or write those values into the backend file. OCI's S3 compatibility layer does not provide the DynamoDB locking used by AWS S3 backends, and Terraform 1.5.7 predates S3 lockfiles (on Terraform `>= 1.10`, `use_lockfile = true` can be uncommented in `backend.dev.hcl`). Serialize all plan/apply operations in one protected CI environment and enable Object Storage versioning for recovery.

## Initialize and review development

From `infra/terraform/oci/environments/dev`:

```bash
cp terraform.tfvars.example terraform.tfvars
terraform init
terraform fmt -check -recursive ../..
terraform validate
terraform plan -out=dev.tfplan
```

For OCI Object Storage state, create the two ignored backend files described
above and initialize with `terraform init -backend-config=../../backend.dev.hcl`
instead.

Review the plan carefully for paid shapes, storage above free quotas, unexpected public ingress, and identity policy scope before applying. No cloud apply is performed by repository code.

## First boot

Cloud-init performs these steps:

1. Hardens `sshd` (`PermitRootLogin no`, `PasswordAuthentication no`, `KbdInteractiveAuthentication no`), configures `ufw` (allowing `22/tcp`, `80/tcp`, `443/tcp`), and installs Docker Engine, Compose, Git, and `oci-cli==3.97.1`.
2. When `create_data_volume = true`, waits for `/dev/oracleoci/oraclevdb`, formats it only when it has no filesystem, mounts it, and configures it as Docker's data root.
3. Reads the PostgreSQL password and JWT secret through instance-principal authentication, and generates `HOTEL_APP_PASSWORD` and `TOTP_ENCRYPTION_KEY`.
4. Resolves the VM public IP via IMDSv2 metadata unless explicit `frontend_origin` / `api_url` overrides were supplied (defaulting `FRONTEND_ORIGIN` and `API_URL` to `https://$PUBLIC_IP`).
5. Writes `/etc/hotel-app/runtime.env` (mode `0600`) with `IMAGE_TAG=bootstrap`, `SALIMINN_ROOT=/opt/saliminn`, `ENVIRONMENT=production`, `RUST_LOG=warn`, and a URL-encoded `hotel_app` database URL.
6. Clones the configured repository ref, builds `saliminn-backend:bootstrap` and `saliminn-frontend:bootstrap` locally, initializes `/opt/saliminn/initdb`, starts `postgres`, runs `apply-patches.sh`, and provisions `hotel_app` (`deploy/db-least-privilege.sql`).
7. Enables the `hotel-app-compose.service` systemd unit and starts the stack.

Changing cloud-init inputs in Terraform does not guarantee that cloud-init reruns on an existing VM. Replace the development instance or perform the equivalent reviewed operation manually when changing repository refs, bootstrap hooks, origins, or Compose configuration.

Inspect bootstrap status with the `cloud_init_log_command` output. Useful on-instance checks are:

```bash
sudo cloud-init status --wait
sudo journalctl -u hotel-app-compose --no-pager
sudo docker compose --env-file /etc/hotel-app/runtime.env \
  -f /opt/hotel-app/deploy/docker-compose.prod.yml ps
```

With no origin overrides, `bootstrap.sh.tftpl` defaults `FRONTEND_ORIGIN` and `API_URL` to `https://PUBLIC_IP` (same-origin HTTPS, no `:3030`; set explicit `frontend_origin` and attach a TLS reverse proxy via `pre_compose_script`). When a domain or TLS reverse proxy is configured, set both `frontend_origin` and `api_url`, update exact `allowed_origins` and `passkey_rp_id`, and set `trust_proxy_headers = true` only when that proxy overwrites forwarded-client headers.

## Storage and teardown

Without a data volume, the PostgreSQL and upload Docker volumes live on the instance boot volume and disappear when Terraform destroys the instance. With `create_data_volume = true`, Docker data moves to the attached block volume, but that volume is still Terraform-managed and is deleted during a normal destroy. Add explicit backup/export and retention controls before storing anything valuable.

Do not use `terraform destroy` as a troubleshooting step when the database contains data that has not been exported and restored successfully elsewhere.
