use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::models::{CreateListInput, List, ListFolder, ListTree, UpdateListInput};

pub struct ListRepo;

impl ListRepo {
    pub fn create_folder(db: &DidaDb, name: &str, sort_order: i64) -> Result<ListFolder> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation("folder name cannot be empty".into()));
        }
        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            tx.execute(
                "INSERT INTO list_folders (id, name, sort_order, is_collapsed, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, 0, ?4, ?4, NULL)",
                params![id, trimmed, sort_order, now],
            )?;

            let patch = json!({
                "id": id,
                "name": trimmed,
                "sort_order": sort_order,
                "is_collapsed": false,
                "created_at": now,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            DidaDb::record_sync_op(tx, db.device_id(), hlc, "list_folder", &id, &patch)?;

            Ok(ListFolder {
                id,
                name: trimmed.to_string(),
                sort_order,
                is_collapsed: false,
                created_at: now,
                updated_at: now,
                deleted_at: None,
            })
        })
    }

    pub fn create_list(db: &DidaDb, input: CreateListInput) -> Result<List> {
        let trimmed = input.name.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation("list name cannot be empty".into()));
        }
        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        db.with_immediate_tx(|tx| {
            if let Some(folder_id) = input.folder_id.as_deref() {
                ensure_active_folder(tx, folder_id)?;
            }
            let hlc = db.next_hlc();

            tx.execute(
                "INSERT INTO lists (id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, NULL)",
                params![
                    id,
                    input.folder_id,
                    trimmed,
                    input.color,
                    input.icon,
                    input.sort_order,
                    now
                ],
            )?;

            let patch = json!({
                "id": id,
                "folder_id": input.folder_id,
                "name": trimmed,
                "color": input.color,
                "icon": input.icon,
                "sort_order": input.sort_order,
                "created_at": now,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            DidaDb::record_sync_op(tx, db.device_id(), hlc, "list", &id, &patch)?;

            Ok(List {
                id,
                folder_id: input.folder_id,
                name: trimmed.to_string(),
                color: input.color,
                icon: input.icon,
                sort_order: input.sort_order,
                created_at: now,
                updated_at: now,
                deleted_at: None,
            })
        })
    }

    pub fn list_all(db: &DidaDb) -> Result<ListTree> {
        let conn = db.conn();
        let mut folder_stmt = conn.prepare(
            "SELECT id, name, sort_order, is_collapsed, created_at, updated_at, deleted_at
             FROM list_folders
             WHERE deleted_at IS NULL
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let folders = folder_stmt
            .query_map([], map_folder)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut list_stmt = conn.prepare(
            "SELECT id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at
             FROM lists
             WHERE deleted_at IS NULL
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let lists = list_stmt
            .query_map([], map_list)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(ListTree { folders, lists })
    }

    pub fn update_list(db: &DidaDb, id: &str, input: UpdateListInput) -> Result<List> {
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let mut list = fetch_active_list(tx, id)?;
            let mut patch = Map::new();

            if let Some(folder_id) = input.folder_id {
                if let Some(fid) = folder_id.as_deref() {
                    ensure_active_folder(tx, fid)?;
                }
                patch.insert("folder_id".into(), json!(folder_id));
                list.folder_id = folder_id;
            }
            if let Some(name) = input.name {
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    return Err(DidaError::Validation("list name cannot be empty".into()));
                }
                patch.insert("name".into(), json!(trimmed));
                list.name = trimmed.to_string();
            }
            if let Some(color) = input.color {
                patch.insert("color".into(), json!(color));
                list.color = color;
            }
            if let Some(icon) = input.icon {
                patch.insert("icon".into(), json!(icon));
                list.icon = icon;
            }
            if let Some(sort_order) = input.sort_order {
                patch.insert("sort_order".into(), json!(sort_order));
                list.sort_order = sort_order;
            }

            if patch.is_empty() {
                return Ok(list);
            }

            let hlc = db.next_hlc();
            list.updated_at = now;
            patch.insert("updated_at".into(), json!(now));

            tx.execute(
                "UPDATE lists
                 SET folder_id = ?1, name = ?2, color = ?3, icon = ?4, sort_order = ?5, updated_at = ?6
                 WHERE id = ?7",
                params![
                    list.folder_id,
                    list.name,
                    list.color,
                    list.icon,
                    list.sort_order,
                    now,
                    id
                ],
            )?;

            DidaDb::record_sync_op(
                tx,
                db.device_id(),
                hlc,
                "list",
                id,
                &Value::Object(patch).to_string(),
            )?;

            Ok(list)
        })
    }

    pub fn delete_list(db: &DidaDb, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let deleted_at: Option<Option<i64>> = tx
                .query_row(
                    "SELECT deleted_at FROM lists WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;

            match deleted_at {
                None => return Err(DidaError::NotFound(format!("list {id}"))),
                Some(Some(_)) => return Ok(()),
                Some(None) => {}
            }
            let hlc = db.next_hlc();

            let mut stmt = tx.prepare(
                "SELECT id FROM tasks WHERE list_id = ?1 AND deleted_at IS NULL",
            )?;
            let task_ids = stmt
                .query_map([id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);

            tx.execute(
                "UPDATE tasks SET list_id = NULL, updated_at = ?1 WHERE list_id = ?2 AND deleted_at IS NULL",
                params![now, id],
            )?;
            for task_id in task_ids {
                let patch = json!({ "list_id": Value::Null, "updated_at": now }).to_string();
                DidaDb::record_sync_op(tx, db.device_id(), hlc, "task", &task_id, &patch)?;
            }

            tx.execute(
                "UPDATE lists SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            let patch = json!({ "deleted_at": now, "updated_at": now }).to_string();
            DidaDb::record_sync_op(tx, db.device_id(), hlc, "list", id, &patch)?;

            Ok(())
        })
    }
}

fn ensure_active_folder(tx: &Transaction<'_>, folder_id: &str) -> Result<()> {
    let deleted_at: Option<Option<i64>> = tx
        .query_row(
            "SELECT deleted_at FROM list_folders WHERE id = ?1",
            [folder_id],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        Some(None) => Ok(()),
        Some(Some(_)) => Err(DidaError::Validation(format!(
            "list folder {folder_id} is deleted"
        ))),
        None => Err(DidaError::NotFound(format!("list folder {folder_id}"))),
    }
}

fn fetch_active_list(tx: &Transaction<'_>, id: &str) -> Result<List> {
    let list = tx
        .query_row(
            "SELECT id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at
             FROM lists
             WHERE id = ?1 AND deleted_at IS NULL",
            [id],
            map_list,
        )
        .optional()?;
    list.ok_or_else(|| DidaError::NotFound(format!("list {id}")))
}

fn map_folder(row: &Row<'_>) -> rusqlite::Result<ListFolder> {
    Ok(ListFolder {
        id: row.get(0)?,
        name: row.get(1)?,
        sort_order: row.get(2)?,
        is_collapsed: row.get::<_, i64>(3)? != 0,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        deleted_at: row.get(6)?,
    })
}

fn map_list(row: &Row<'_>) -> rusqlite::Result<List> {
    Ok(List {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        name: row.get(2)?,
        color: row.get(3)?,
        icon: row.get(4)?,
        sort_order: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        deleted_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        CreateListInput, CreateTaskInput, DidaDb, DidaError, ListRepo, TaskFilter, TaskRepo,
        UpdateListInput,
    };

    #[test]
    fn list_and_folder_crud_records_sync_ops_and_detaches_tasks_on_delete() {
        let db = DidaDb::open_in_memory().unwrap();
        let folder = ListRepo::create_folder(&db, "Work", 1).unwrap();
        assert_eq!(uuid::Uuid::parse_str(&folder.id).unwrap().get_version_num(), 7);

        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                folder_id: Some(folder.id.clone()),
                name: "Projects".into(),
                color: Some("#3B82F6".into()),
                icon: Some("briefcase".into()),
                sort_order: 2,
            },
        )
        .unwrap();
        assert_eq!(list.folder_id.as_deref(), Some(folder.id.as_str()));

        let tree = ListRepo::list_all(&db).unwrap();
        assert_eq!(tree.folders.len(), 1);
        assert_eq!(tree.lists.len(), 1);

        let updated = ListRepo::update_list(
            &db,
            &list.id,
            UpdateListInput {
                name: Some("Active Projects".into()),
                folder_id: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Active Projects");
        assert!(updated.folder_id.is_none());

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Ship M1".into(),
                list_id: Some(list.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(task.list_id.as_deref(), Some(list.id.as_str()));

        ListRepo::delete_list(&db, &list.id).unwrap();
        let tree_after = ListRepo::list_all(&db).unwrap();
        assert!(tree_after.lists.is_empty());

        let detached = TaskRepo::get(&db, &task.id).unwrap();
        assert!(detached.list_id.is_none());
        assert_eq!(TaskRepo::list(&db, TaskFilter::inbox()).unwrap().len(), 1);

        let sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        // folder create + list create + list update + task create + task detach + list delete
        assert_eq!(sync_ops, 6);

        let err = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "   ".into(),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, DidaError::Validation(_)));
    }
}
