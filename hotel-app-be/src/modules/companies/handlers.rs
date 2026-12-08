//! Company handlers
//!
//! Handles company CRUD operations for direct billing.

use axum::{
    Json,
    extract::{Path, Query, State},
};

use super::service as company_service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;
use crate::models::{Company, CompanyCreateRequest, CompanyListQuery, CompanyUpdateRequest};

crate::define_permissions! {
    pub struct CompaniesRead = "companies:read";
    pub struct CompaniesCreate = "companies:create";
    pub struct CompaniesUpdate = "companies:update";
    pub struct CompaniesDelete = "companies:delete";
}

/// List all companies with optional filters
pub async fn list_companies_handler(
    _auth: RequirePermission<CompaniesRead>,
    State(pool): State<DbPool>,
    Query(query): Query<CompanyListQuery>,
) -> Result<Json<Vec<Company>>, ApiError> {
    Ok(Json(company_service::list_companies(&pool, &query).await?))
}

/// Get a single company by ID
pub async fn get_company_handler(
    _auth: RequirePermission<CompaniesRead>,
    State(pool): State<DbPool>,
    Path(company_id): Path<i64>,
) -> Result<Json<Company>, ApiError> {
    Ok(Json(company_service::get_company(&pool, company_id).await?))
}

/// Create a new company
pub async fn create_company_handler(
    State(pool): State<DbPool>,
    auth: RequirePermission<CompaniesCreate>,
    Json(input): Json<CompanyCreateRequest>,
) -> Result<Json<Company>, ApiError> {
    Ok(Json(
        company_service::create_company(&pool, input, auth.user_id()).await?,
    ))
}

/// Update a company
pub async fn update_company_handler(
    State(pool): State<DbPool>,
    auth: RequirePermission<CompaniesUpdate>,
    Path(company_id): Path<i64>,
    Json(input): Json<CompanyUpdateRequest>,
) -> Result<Json<Company>, ApiError> {
    Ok(Json(
        company_service::update_company_as(&pool, Some(auth.user_id()), company_id, input).await?,
    ))
}

/// Delete a company
pub async fn delete_company_handler(
    State(pool): State<DbPool>,
    auth: RequirePermission<CompaniesDelete>,
    Path(company_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    company_service::delete_company_as(&pool, Some(auth.user_id()), company_id).await?;

    Ok(Json(serde_json::json!({
        "message": "Company deleted successfully"
    })))
}
