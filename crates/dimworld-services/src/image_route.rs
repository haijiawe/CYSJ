//! 图像后端路由：显式指定或本地优先、云端回退。

use super::*;

/// 显式 `provider=local|cloud` 时只走指定后端，失败不会偷偷换后端；
/// `auto`（或缺省）先试本地，本地报错且云端可用时才回退。这样既能让
/// 有 Intel AIPC 的机器用本地模型，也能让普通机器继续用云端。
pub struct RoutedImage {
    local: Option<Arc<dyn ImagePort>>,
    cloud: Option<Arc<dyn ImagePort>>,
    default_backend: ImageBackend,
}

impl RoutedImage {
    pub fn new(
        local: Option<Arc<dyn ImagePort>>,
        cloud: Option<Arc<dyn ImagePort>>,
        default_backend: ImageBackend,
    ) -> Result<Self, ServiceError> {
        if local.is_none() && cloud.is_none() {
            return Err(ServiceError::Protocol(
                "图像路由器至少需要一个本地或云端后端".into(),
            ));
        }
        Ok(Self {
            local,
            cloud,
            default_backend,
        })
    }

    pub fn local_available(&self) -> bool {
        self.local.is_some()
    }

    pub fn cloud_available(&self) -> bool {
        self.cloud.is_some()
    }

    pub fn default_backend(&self) -> ImageBackend {
        self.default_backend
    }

    fn mode(&self, requested: Option<&str>) -> Result<ImageBackend, ServiceError> {
        match requested {
            Some(raw) if !raw.trim().is_empty() => ImageBackend::parse(Some(raw)),
            _ => Ok(self.default_backend),
        }
    }

    fn local_port(&self) -> Result<Arc<dyn ImagePort>, ServiceError> {
        self.local
            .as_ref()
            .map(Arc::clone)
            .ok_or_else(|| ServiceError::Unavailable("本地图像服务不可用".into()))
    }

    fn cloud_port(&self) -> Result<Arc<dyn ImagePort>, ServiceError> {
        self.cloud
            .as_ref()
            .map(Arc::clone)
            .ok_or_else(|| ServiceError::Unavailable("云端图像服务未配置".into()))
    }
}

#[async_trait]
impl ImagePort for RoutedImage {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let mode = self.mode(request.provider.as_deref())?;
        match mode {
            ImageBackend::Local => {
                let mut result = self.local_port()?.generate(request).await?;
                result.backend = Some("local".into());
                Ok(result)
            }
            ImageBackend::Cloud => {
                let mut result = self.cloud_port()?.generate(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
            ImageBackend::Auto => {
                if self.local.is_some() {
                    let local = self.local_port()?;
                    match local.generate(request.clone()).await {
                        Ok(mut result) => {
                            result.backend = Some("local".into());
                            return Ok(result);
                        }
                        Err(local_error) if self.cloud.is_some() => {
                            let mut result = self.cloud_port()?.generate(request).await?;
                            result.backend = Some("cloud".into());
                            let prior = result.revised_prompt.take();
                            result.revised_prompt = Some(match prior {
                                Some(prompt) => {
                                    format!("{prompt}（本地失败后回退云端：{local_error}）")
                                }
                                None => format!("本地失败后回退云端：{local_error}"),
                            });
                            return Ok(result);
                        }
                        Err(error) => return Err(error),
                    }
                }
                let mut result = self.cloud_port()?.generate(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
        }
    }

    async fn edit(&self, request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        let mode = self.mode(request.provider.as_deref())?;
        match mode {
            ImageBackend::Local => {
                let mut result = self.local_port()?.edit(request).await?;
                result.backend = Some("local".into());
                Ok(result)
            }
            ImageBackend::Cloud => {
                let mut result = self.cloud_port()?.edit(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
            ImageBackend::Auto => {
                if self.local.is_some() {
                    let local = self.local_port()?;
                    match local.edit(request.clone()).await {
                        Ok(mut result) => {
                            result.backend = Some("local".into());
                            return Ok(result);
                        }
                        Err(local_error) if self.cloud.is_some() => {
                            let mut result = self.cloud_port()?.edit(request).await?;
                            result.backend = Some("cloud".into());
                            if let Some(prompt) = result.revised_prompt.as_mut() {
                                prompt.push_str(&format!("（本地失败后回退云端：{local_error}）"));
                            } else {
                                result.revised_prompt =
                                    Some(format!("本地失败后回退云端：{local_error}"));
                            }
                            return Ok(result);
                        }
                        Err(error) => return Err(error),
                    }
                }
                let mut result = self.cloud_port()?.edit(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
        }
    }
}
