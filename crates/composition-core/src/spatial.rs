use serde::{Deserialize, Serialize};

pub type Matrix3 = [[f32; 3]; 3];
#[cfg(test)]
pub const IDENTITY: Matrix3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformTargets {
    #[serde(default = "default_true")] pub raster: bool,
    #[serde(default = "default_true")] pub curves: bool,
    #[serde(default = "default_true")] pub points: bool,
    #[serde(default)] pub excluded: Vec<String>,
}
fn default_true() -> bool { true }
impl Default for TransformTargets {
    fn default() -> Self { Self { raster: true, curves: true, points: true, excluded: Vec::new() } }
}
impl TransformTargets {
    pub fn valid(&self) -> bool { self.excluded.len() <= 1024 && self.excluded.iter().all(|name| !name.is_empty() && name.len() <= 4096 && !name.chars().any(char::is_control)) }
    pub fn named(&self, name: &str) -> bool { !self.excluded.iter().any(|value| value == name) }
}

pub fn matrix_multiply(a: Matrix3, b: Matrix3) -> Matrix3 {
    let mut result = [[0.0; 3]; 3];
    for row in 0..3 { for column in 0..3 { result[row][column] = (0..3).map(|k| a[row][k] * b[k][column]).sum(); } }
    result
}

pub fn matrix_from_basis(basis: [[f32; 2]; 3], dimensions: [u32; 2]) -> Matrix3 {
    let [width, height] = dimensions.map(|value| value as f32);
    let [p0, px, py] = basis;
    [[px[0]-p0[0], (py[0]-p0[0])*width/height.max(1.0), p0[0]*width],
     [(px[1]-p0[1])*height/width.max(1.0), py[1]-p0[1], p0[1]*height],
     [0.0, 0.0, 1.0]]
}

pub fn pan_matrix(origin: [f32; 2], zoom_stops: f32, movement: [f32; 2]) -> Matrix3 {
    let s = 2.0_f32.powf(zoom_stops);
    [[s, 0.0, origin[0] * (1.0 - s) + movement[0]], [0.0, s, origin[1] * (1.0 - s) + movement[1]], [0.0, 0.0, 1.0]]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformDragMode { Move, Rotate, ScaleAxis, ScaleUniform, Skew }

pub fn transform_drag(basis: &mut [[f32; 2]; 3], rotate_pivot: &mut [f32; 2], scale_pivot: &mut [f32; 2], index: usize, cursor: [f32; 2], mode: TransformDragMode) {
    if index >= 3 || !cursor.iter().all(|v| v.is_finite()) { return; }
    let old = basis[index];
    let delta = [cursor[0] - old[0], cursor[1] - old[1]];
    match (index, mode) {
        (0, TransformDragMode::Move) => {
            for point in basis.iter_mut() { point[0] += delta[0]; point[1] += delta[1]; }
            for point in [rotate_pivot, scale_pivot] { point[0] += delta[0]; point[1] += delta[1]; }
        }
        (0, TransformDragMode::Rotate) => {
            let pivot = *rotate_pivot;
            let a = [old[0] - pivot[0], old[1] - pivot[1]];
            let b = [cursor[0] - pivot[0], cursor[1] - pivot[1]];
            if a[0]*a[0]+a[1]*a[1] < 1e-10 || b[0]*b[0]+b[1]*b[1] < 1e-10 { return; }
            let theta = (a[0]*b[1]-a[1]*b[0]).atan2(a[0]*b[0]+a[1]*b[1]);
            let (s,c) = theta.sin_cos();
            for point in basis.iter_mut().chain(std::iter::once(scale_pivot)) {
                let x = point[0]-pivot[0]; let y = point[1]-pivot[1];
                *point = [pivot[0] + c*x - s*y, pivot[1] + s*x + c*y];
            }
        }
        (1 | 2, TransformDragMode::ScaleAxis | TransformDragMode::ScaleUniform) => {
            let pivot = *scale_pivot;
            let a = [old[0] - pivot[0], old[1] - pivot[1]];
            let b = [cursor[0] - pivot[0], cursor[1] - pivot[1]];
            if mode == TransformDragMode::ScaleUniform {
                let denominator = a[0]*a[0]+a[1]*a[1];
                if denominator < 1e-10 { return; }
                let factor = (b[0]*b[0]+b[1]*b[1]).sqrt()/denominator.sqrt();
                if !factor.is_finite() { return; }
                for point in basis.iter_mut().chain(std::iter::once(rotate_pivot)) { point[0] = pivot[0]+(point[0]-pivot[0])*factor; point[1] = pivot[1]+(point[1]-pivot[1])*factor; }
            } else {
                let other = if index == 1 { 2 } else { 1 };
                let axis = [basis[index][0]-basis[0][0], basis[index][1]-basis[0][1]];
                let cross_axis = [basis[other][0]-basis[0][0], basis[other][1]-basis[0][1]];
                let determinant = axis[0]*cross_axis[1]-axis[1]*cross_axis[0];
                if determinant.abs() < 1e-10 { return; }
                let coordinate = |d: [f32;2]| (d[0]*cross_axis[1]-d[1]*cross_axis[0])/determinant;
                let denominator = coordinate(a);
                if denominator.abs() < 1e-10 { return; }
                let factor = coordinate(b)/denominator;
                if !factor.is_finite() { return; }
                let scale_point = |p: &mut [f32;2]| { let t = coordinate([p[0]-pivot[0],p[1]-pivot[1]]); p[0] += (factor-1.0)*t*axis[0]; p[1] += (factor-1.0)*t*axis[1]; };
                for point in basis.iter_mut().chain(std::iter::once(rotate_pivot)) { scale_point(point); }
            }
        }
        (1 | 2, TransformDragMode::Skew) => {
            let other = if index == 1 { 2 } else { 1 };
            let axis = [basis[other][0]-basis[0][0], basis[other][1]-basis[0][1]];
            let length = (axis[0]*axis[0]+axis[1]*axis[1]).sqrt().max(1e-10);
            let projection = (delta[0]*axis[0]+delta[1]*axis[1])/length;
            basis[index] = [old[0]+projection*axis[0]/length, old[1]+projection*axis[1]/length];
        }
        _ => { basis[index] = cursor; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn basis_identity_and_shear() {
        assert_eq!(matrix_from_basis([[0.0,0.0],[1.0,0.0],[0.0,1.0]],[400,200]), IDENTITY);
        let m = matrix_from_basis([[0.25,0.0],[1.25,0.0],[0.75,1.0]],[400,200]);
        assert_eq!(m[0], [1.0, 1.0, 100.0]);
    }
    #[test] fn matrix_composition() {
        let a = pan_matrix([0.0,0.0], 1.0, [4.0,3.0]);
        let b = pan_matrix([0.0,0.0], 0.0, [5.0,1.0]);
        assert_eq!(matrix_multiply(a,b)[0][2], 14.0);
    }
    #[test] fn move_moves_both_pivots() {
        let mut basis = [[0.0,0.0],[1.0,0.0],[0.0,1.0]];
        let mut rotate=[0.3,0.3]; let mut scale=[0.6,0.6];
        transform_drag(&mut basis,&mut rotate,&mut scale,0,[0.2,0.1],TransformDragMode::Move);
        assert!((rotate[0]-0.5).abs() < 1e-6); assert!((scale[1]-0.7).abs() < 1e-6);
    }
}

pub fn matrix_inverse(m: Matrix3) -> Option<Matrix3> {
    let a = m.map(|row| row.map(f64::from));
    let [[x,y,z],[u,v,w],[p,q,r]] = a;
    let cof = [[v*r-w*q,z*q-y*r,y*w-z*v],[w*p-u*r,x*r-z*p,z*u-x*w],[u*q-v*p,y*p-x*q,x*v-y*u]];
    let det = x*cof[0][0]+y*cof[1][0]+z*cof[2][0];
    if !det.is_finite() || det == 0.0 { return None; }
    let result = cof.map(|row| row.map(|value| (value/det) as f32));
    result.iter().flatten().all(|v| v.is_finite()).then_some(result)
}

pub fn matrix_point(m: Matrix3, p: [f32; 2]) -> Option<[f32; 2]> {
    let x = f64::from(p[0]); let y = f64::from(p[1]);
    let dot = |row: usize| f64::from(m[row][0])*x+f64::from(m[row][1])*y+f64::from(m[row][2]);
    let w = dot(2);
    if !w.is_finite() || w.abs() < 1e-12 { return None; }
    let result = [(dot(0)/w) as f32,(dot(1)/w) as f32];
    result.iter().all(|v| v.is_finite()).then_some(result)
}

pub fn four_points_matrix(corners: [[f32; 2]; 4], size: [u32; 2]) -> Option<Matrix3> {
    if size.contains(&0) || corners.iter().flatten().any(|v| !v.is_finite()) { return None; }
    let src = [[0.0_f64,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]];
    let mut rows = [[0.0_f64; 9]; 8];
    for i in 0..4 {
        let [x,y] = src[i]; let [u,v] = corners[i].map(f64::from);
        rows[2*i] = [x,y,1.0,0.0,0.0,0.0,-u*x,-u*y,u];
        rows[2*i+1] = [0.0,0.0,0.0,x,y,1.0,-v*x,-v*y,v];
    }
    for i in 0..8 {
        let pivot = (i..8).max_by(|a,b| rows[*a][i].abs().total_cmp(&rows[*b][i].abs()))?;
        if rows[pivot][i].abs() < 1e-12 { return None; }
        rows.swap(i,pivot);
        let scale = rows[i][i];
        for j in i..9 { rows[i][j] /= scale; }
        let row = rows[i];
        for k in 0..8 { if k != i { let factor = rows[k][i]; for j in i..9 { rows[k][j] -= factor*row[j]; } } }
    }
    let h: [f32;8] = std::array::from_fn(|i| rows[i][8] as f32);
    let [w,hgt] = size.map(|v| v as f32);
    let m = [[h[0],h[1]*w/hgt,h[2]*w],[h[3]*hgt/w,h[4],h[5]*hgt],[h[6]/w,h[7]/hgt,1.0]];
    matrix_inverse(m).map(|_| m)
}

#[cfg(test)]
mod projective_tests {
    use super::*;
    #[test] fn projective_corners_and_inverse() {
        let corners = [[0.1,0.2],[0.9,0.0],[0.8,0.8],[0.2,1.0]];
        let size = [400,200];
        let matrix = four_points_matrix(corners,size).unwrap();
        let inverse = matrix_inverse(matrix).unwrap();
        for (p,q) in [[0.0,0.0],[400.0,0.0],[400.0,200.0],[0.0,200.0]].into_iter().zip(corners) {
            let mapped = matrix_point(matrix,p).unwrap();
            assert!((mapped[0]-400.0*q[0]).abs()<0.001 && (mapped[1]-200.0*q[1]).abs()<0.001);
            let original = matrix_point(inverse,mapped).unwrap();
            assert!((original[0]-p[0]).abs()<0.001 && (original[1]-p[1]).abs()<0.001);
        }
        assert!(four_points_matrix([[0.0;2];4],size).is_none());
    }
}
