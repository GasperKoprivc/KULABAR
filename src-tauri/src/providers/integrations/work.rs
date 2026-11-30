use super::*;
use chrono::{Duration as DateDuration, Utc};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

pub async fn imap_read(credential: &Credential) -> Result<Value, &'static str> {
    let email = credential.auxiliary.clone();
    let password: String = credential
        .secret
        .chars()
        .filter(|value| !value.is_whitespace())
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        let host = "imap.gmail.com";
        let address = (host, 993)
            .to_socket_addrs()
            .map_err(|_| OFFLINE)?
            .next()
            .ok_or(OFFLINE)?;
        let socket =
            TcpStream::connect_timeout(&address, Duration::from_secs(8)).map_err(|_| OFFLINE)?;
        let _ = socket.set_read_timeout(Some(Duration::from_secs(8)));
        let _ = socket.set_write_timeout(Some(Duration::from_secs(8)));
        let tls = native_tls::TlsConnector::new()
            .map_err(|_| OFFLINE)?
            .connect(host, socket)
            .map_err(|_| OFFLINE)?;
        let client = imap::Client::new(tls);
        let mut session = client
            .login(email, password)
            .map_err(|_| "Gmail rejected the sign-in. Check the Gmail address and app password.")?;
        let count = session
            .status("INBOX", "(UNSEEN)")
            .map_err(|_| "Gmail could not read the unread count.")?
            .unseen;
        let _ = session.logout();
        Ok(metric(count, "Gmail unread"))
    })
    .await
    .unwrap_or(Err(OFFLINE))
}

fn span() -> (String, String) {
    let now = Utc::now();
    (
        (now - DateDuration::days(1)).to_rfc3339(),
        (now + DateDuration::days(14)).to_rfc3339(),
    )
}
fn graph_date(value: &Value) -> String {
    let date = string(&value["dateTime"]);
    if chrono::DateTime::parse_from_rfc3339(date).is_ok() {
        date.to_owned()
    } else {
        format!("{date}Z")
    }
}
fn joined(reference: &str) -> Result<(&str, &str), &'static str> {
    let (a, b) = reference.split_once('/').ok_or(CONFIGURE)?;
    if a.is_empty() || b.is_empty() || b.contains('/') {
        return Err(CONFIGURE);
    }
    Ok((a, b))
}

async fn github(
    api: &Api<'_>,
    kind: &str,
    fields: &Fields,
    credential: &Credential,
) -> Result<Value, &'static str> {
    let request = |url| {
        api.client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&credential.secret)
    };
    match kind {
        "github-activity" => {
            let login = field(fields, "reference")?;
            let now = Utc::now();
            let from = (now - DateDuration::days(83)).to_rfc3339();
            let request=api.client.post("https://api.github.com/graphql").bearer_auth(&credential.secret).json(&json!({
                "query":"query($login:String!,$from:DateTime!){user(login:$login){contributionsCollection(from:$from){contributionCalendar{totalContributions weeks{contributionDays{date contributionCount}}}}}}",
                "variables":{"login":login,"from":from},
            }));
            let data = api.data(request).await?;
            let calendar = &data["data"]["user"]["contributionsCollection"]["contributionCalendar"];
            let mut points: Vec<f64> = array(&calendar["weeks"])
                .iter()
                .flat_map(|week| array(&week["contributionDays"]))
                .filter_map(|day| number(&day["contributionCount"]))
                .collect();
            if points.len() > 84 {
                points.drain(..points.len() - 84);
            }
            let streak = points
                .iter()
                .rev()
                .skip(usize::from(points.last() == Some(&0.0)))
                .take_while(|&&value| value > 0.0)
                .count();
            Ok(
                json!({"value":calendar["totalContributions"],"label":format!("{streak} day streak"),"grid":points,
                "link":format!("https://github.com/{login}")}),
            )
        }
        "github-actions" => {
            let (owner, repo) = joined(field(fields, "reference")?)?;
            let url = endpoint(
                "https://api.github.com/repos/",
                &[owner, repo, "actions", "runs"],
            )?;
            let response = api
                .data(request(url.to_string()).query(&[("per_page", 8)]))
                .await?;
            let items = array(&response["workflow_runs"])
                .iter()
                .map(|run| {
                    item(
                        &run["name"],
                        run["conclusion"]
                            .as_str()
                            .unwrap_or_else(|| string(&run["status"])),
                        &run["html_url"],
                    )
                })
                .collect();
            Ok(feed(items, "Recent workflow runs"))
        }
        "github-notifications" | "github-overview" => {
            let response = api
                .data(
                    request("https://api.github.com/notifications".into())
                        .query(&[("per_page", "30")]),
                )
                .await?;
            let items: Vec<_> = array(&response)
                .iter()
                .map(|notification| {
                    item(
                        &notification["subject"]["title"],
                        &notification["repository"]["full_name"],
                        Some("https://github.com/notifications"),
                    )
                })
                .collect();
            if kind == "github-overview" {
                let user = api
                    .data(request("https://api.github.com/user".into()))
                    .await?;
                let login = string(&user["login"]);
                let user_query = format!("is:pr is:open author:{login}");
                let prs = api
                    .data(
                        request("https://api.github.com/search/issues".into())
                            .query(&[("q", user_query.as_str()), ("per_page", "1")]),
                    )
                    .await?;
                let url = endpoint("https://api.github.com/users/", &[login, "starred"])?;
                let stars = api
                    .response(request(url.to_string()).query(&[("per_page", "1")]))
                    .await?;
                let pages = stars
                    .headers()
                    .get("link")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|header| {
                        header
                            .split(',')
                            .find(|section| section.contains("rel=\"last\""))
                    })
                    .and_then(|section| section.split('<').nth(1)?.split('>').next())
                    .and_then(|url| Url::parse(url).ok())
                    .and_then(|url| {
                        url.query_pairs()
                            .find(|(key, _)| key == "page")
                            .and_then(|(_, value)| value.parse::<usize>().ok())
                    });
                let star_items: Value = stars.json().await.map_err(|_| INVALID)?;
                return Ok(
                    json!({"value":items.len(),"label":format!("Unread · {login}"),"items":items,
                    "metrics":[{"name":"Open PRs","value":prs["total_count"]},{"name":"Starred","value":pages.unwrap_or_else(||array(&star_items).len())}]}),
                );
            }
            Ok(feed(items, "Recent unread notifications"))
        }
        _ => Err(INVALID),
    }
}

pub async fn read(
    api: &Api<'_>,
    kind: &str,
    fields: &Fields,
    credential: &Credential,
) -> Result<Value, &'static str> {
    let client = api.client;
    let secret = &credential.secret;
    let bearer = |url: &str| client.get(url).bearer_auth(secret);
    match kind {
        "github-activity" | "github-actions" | "github-overview" | "github-notifications" => {
            github(api, kind, fields, credential).await
        }
        "linear" => {
            let request=client.post("https://api.linear.app/graphql").header("Authorization",secret).json(&json!({
                "query":"query { viewer { assignedIssues(first:20) { nodes { title identifier url state { name type } } } } }",
            }));
            let data = api.data(request).await?;
            let issues = array(&data["data"]["viewer"]["assignedIssues"]["nodes"])
                .iter()
                .filter(|issue| {
                    !matches!(string(&issue["state"]["type"]), "completed" | "canceled")
                })
                .map(|issue| item(&issue["title"], &issue["state"]["name"], &issue["url"]))
                .collect();
            Ok(feed(issues, "Assigned issues"))
        }
        "supabase" => {
            let id = field(fields, "reference")?;
            let url = endpoint("https://api.supabase.com/v1/projects/", &[id])?;
            let data = api.data(client.get(url).bearer_auth(secret)).await?;
            Ok(metric(
                data["status"].as_str().ok_or(INVALID)?,
                data["name"].as_str().unwrap_or("Supabase project"),
            ))
        }
        "vercel" => {
            let reference = field(fields, "reference")?;
            let data = api
                .data(
                    bearer("https://api.vercel.com/v6/deployments")
                        .query(&[("projectId", reference), ("limit", "8")]),
                )
                .await?;
            let items = array(&data["deployments"])
                .iter()
                .map(|row| {
                    let domain = string(&row["url"]);
                    let link = (!domain.is_empty()).then(|| format!("https://{domain}"));
                    item(&row["name"], &row["readyState"], link)
                })
                .collect();
            Ok(feed(items, "Vercel deployments"))
        }
        "netlify" => {
            let site = field(fields, "reference")?;
            let url = endpoint("https://api.netlify.com/api/v1/sites/", &[site, "deploys"])?;
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("per_page", 8)]),
                )
                .await?;
            Ok(feed(
                array(&data)
                    .iter()
                    .map(|row| item(&row["name"], &row["state"], &row["deploy_ssl_url"]))
                    .collect(),
                "Netlify deployments",
            ))
        }
        "cloudflare" => {
            let (account, project) = joined(field(fields, "reference")?)?;
            let url = endpoint(
                "https://api.cloudflare.com/client/v4/accounts/",
                &[account, "pages", "projects", project, "deployments"],
            )?;
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("per_page", 8)]),
                )
                .await?;
            Ok(feed(
                array(&data["result"])
                    .iter()
                    .map(|row| {
                        item(
                            &row["environment"],
                            &row["latest_stage"]["status"],
                            &row["url"],
                        )
                    })
                    .collect(),
                "Cloudflare Pages",
            ))
        }
        "sentry" => {
            let (organization, project) = joined(field(fields, "reference")?)?;
            let url = endpoint(
                "https://sentry.io/api/0/projects/",
                &[organization, project, "issues", ""],
            )?;
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("query", "is:unresolved"), ("limit", "12")]),
                )
                .await?;
            Ok(feed(
                array(&data)
                    .iter()
                    .map(|row| item(&row["title"], &row["level"], &row["permalink"]))
                    .collect(),
                "Recent unresolved issues",
            ))
        }
        "uptime-monitor" => {
            let data = api
                .data(
                    client
                        .post("https://api.uptimerobot.com/v2/getMonitors")
                        .form(&[
                            ("api_key", secret.as_str()),
                            ("format", "json"),
                            ("limit", "25"),
                        ]),
                )
                .await?;
            if data["stat"] != "ok" {
                return Err("UptimeRobot did not accept this key.");
            }
            let monitors = array(&data["monitors"]);
            let items = monitors
                .iter()
                .map(|row| {
                    let status = match row["status"].as_u64() {
                        Some(2) => "Up",
                        Some(8 | 9) => "Down",
                        Some(0) => "Paused",
                        _ => "Checking",
                    };
                    item(&row["friendly_name"], status, &row["url"])
                })
                .collect();
            Ok(feed(items, "Monitors"))
        }
        "wakatime" => {
            let data = api
                .data(
                    client
                        .get("https://wakatime.com/api/v1/users/current/stats/last_7_days")
                        .basic_auth(secret, Some("")),
                )
                .await?;
            Ok(metric(
                data["data"]["human_readable_total"]
                    .as_str()
                    .ok_or(INVALID)?,
                "Coding · last 7 days",
            ))
        }
        "instagram-followers" => {
            let id = field(fields, "reference")?;
            let url = endpoint("https://graph.instagram.com/v27.0/", &[id])?;
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("fields", "username,followers_count")]),
                )
                .await?;
            Ok(metric(
                number(&data["followers_count"]).ok_or(INVALID)?,
                format!("@{} · followers", string(&data["username"])),
            ))
        }
        "tiktok-followers" => {
            let data = api
                .data(
                    bearer("https://open.tiktokapis.com/v2/user/info/")
                        .query(&[("fields", "display_name,follower_count")]),
                )
                .await?;
            let user = &data["data"]["user"];
            Ok(metric(
                number(&user["follower_count"])
                    .ok_or("The TikTok token needs the user.info.stats scope.")?,
                format!("{} · followers", string(&user["display_name"])),
            ))
        }
        "x-followers" => {
            let data = api
                .data(
                    bearer("https://api.x.com/2/users/me")
                        .query(&[("user.fields", "public_metrics")]),
                )
                .await?;
            let user = &data["data"];
            Ok(metric(
                number(&user["public_metrics"]["followers_count"]).ok_or(INVALID)?,
                format!("@{} · followers", string(&user["username"])),
            ))
        }
        "api-credits" => {
            let data = api
                .data(bearer("https://openrouter.ai/api/v1/credits"))
                .await?;
            let total = number(&data["data"]["total_credits"]).ok_or(INVALID)?;
            let used = number(&data["data"]["total_usage"]).ok_or(INVALID)?;
            Ok(
                json!({"value":total-used,"currency":"USD","label":"OpenRouter credits",
                "metrics":[{"name":"Purchased","value":total},{"name":"Used","value":used}]}),
            )
        }
        "youtube" => {
            let channel = field(fields, "reference")?;
            let data = api
                .data(
                    client
                        .get("https://www.googleapis.com/youtube/v3/channels")
                        .query(&[
                            ("part", "statistics,snippet"),
                            ("id", channel),
                            ("key", secret.as_str()),
                        ]),
                )
                .await?;
            let channel = array(&data["items"])
                .first()
                .ok_or("No matching YouTube channel.")?;
            let count = if channel["statistics"]["hiddenSubscriberCount"] == true {
                None
            } else {
                number(&channel["statistics"]["subscriberCount"])
            };
            Ok(metric(
                count,
                channel["snippet"]["title"]
                    .as_str()
                    .unwrap_or("YouTube subscribers"),
            ))
        }
        "twitch" => {
            let user = field(fields, "reference")?;
            let data = api
                .data(
                    bearer("https://api.twitch.tv/helix/streams")
                        .header("Client-Id", &credential.auxiliary)
                        .query(&[("user_login", user)]),
                )
                .await?;
            let url = format!("https://www.twitch.tv/{user}");
            if let Some(session) = array(&data["data"]).first() {
                Ok(
                    json!({"value":session["viewer_count"],"label":"Live viewers","items":[item(&session["title"],&session["game_name"],url)]}),
                )
            } else {
                Ok(json!({"value":"Offline","label":user,"link":url}))
            }
        }
        "gmail-unread" => imap_read(credential).await,
        "outlook-unread" => {
            let data = api
                .data(
                    bearer("https://graph.microsoft.com/v1.0/me/mailFolders/inbox")
                        .query(&[("$select", "unreadItemCount")]),
                )
                .await?;
            Ok(metric(
                number(&data["unreadItemCount"]).ok_or(INVALID)?,
                "Outlook unread",
            ))
        }
        "google-calendar" => {
            let calendar = fields
                .get("reference")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("primary");
            let url = endpoint(
                "https://www.googleapis.com/calendar/v3/calendars/",
                &[calendar, "events"],
            )?;
            let (from, to) = span();
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("timeMin", &from), ("timeMax", &to)])
                        .query(&[
                            ("singleEvents", "true"),
                            ("orderBy", "startTime"),
                            ("maxResults", "50"),
                        ]),
                )
                .await?;
            let items:Vec<_>=array(&data["items"]).iter().filter(|row|row["status"]!="cancelled").map(|row|{
                let all_day=row["start"]["date"].is_string();
                json!({"title":row["summary"].as_str().unwrap_or("Untitled event"),
                    "start":row["start"]["dateTime"].as_str().unwrap_or_else(||string(&row["start"]["date"])),
                    "end":row["end"]["dateTime"].as_str().unwrap_or_else(||string(&row["end"]["date"])),
                    "allDay":all_day,"location":row["location"]})
            }).collect();
            Ok(json!({"items":items,"configured":true}))
        }
        "outlook-calendar" => {
            let (from, to) = span();
            let data = api
                .data(
                    bearer("https://graph.microsoft.com/v1.0/me/calendarView")
                        .header("Prefer", "outlook.timezone=\"UTC\"")
                        .query(&[("startDateTime", &from), ("endDateTime", &to)])
                        .query(&[
                            ("$select", "subject,start,end,isAllDay,location,isCancelled"),
                            ("$orderby", "start/dateTime"),
                            ("$top", "50"),
                        ]),
                )
                .await?;
            let items:Vec<_>=array(&data["value"]).iter().filter(|row|row["isCancelled"]!=true).map(|row|json!({
                "title":row["subject"].as_str().unwrap_or("Untitled event"),"start":graph_date(&row["start"]),
                "end":graph_date(&row["end"]),"allDay":row["isAllDay"],"location":row["location"]["displayName"],
            })).collect();
            Ok(json!({"items":items,"configured":true}))
        }
        "todoist" => {
            let mut request =
                bearer("https://api.todoist.com/api/v1/tasks").query(&[("limit", "30")]);
            if let Ok(project) = field(fields, "reference") {
                request = request.query(&[("project_id", project)]);
            }
            let data = api.data(request).await?;
            Ok(feed(
                array(&data["results"])
                    .iter()
                    .map(|task| item(&task["content"], &task["due"]["date"], &task["url"]))
                    .collect(),
                "Todoist tasks",
            ))
        }
        "ms-todo" => {
            let list = match field(fields, "reference") {
                Ok(id) => id.to_owned(),
                Err(_) => {
                    let data = api
                        .data(
                            bearer("https://graph.microsoft.com/v1.0/me/todo/lists")
                                .query(&[("$top", "1")]),
                        )
                        .await?;
                    array(&data["value"])
                        .first()
                        .and_then(|list| list["id"].as_str())
                        .ok_or("No Microsoft To Do lists were found.")?
                        .to_owned()
                }
            };
            let url = endpoint(
                "https://graph.microsoft.com/v1.0/me/todo/lists/",
                &[&list, "tasks"],
            )?;
            let data = api
                .data(
                    client
                        .get(url)
                        .bearer_auth(secret)
                        .query(&[("$top", "30"), ("$select", "title,status,dueDateTime")]),
                )
                .await?;
            Ok(feed(
                array(&data["value"])
                    .iter()
                    .filter(|task| task["status"] != "completed")
                    .map(|task| {
                        item(
                            &task["title"],
                            &task["dueDateTime"]["dateTime"],
                            Some("https://to-do.office.com/tasks/"),
                        )
                    })
                    .collect(),
                "Microsoft To Do",
            ))
        }
        _ => Err(INVALID),
    }
}
